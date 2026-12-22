# Status effects (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the original's data-driven
effect engine ("status effects"): the content format, which entities an effect is applied to,
how properties are changed by name, the order of everything one application does, the delay
and duration lists, intervals, stacking, randomness and what is synchronised. Conditions
(`<Conditional>`) are evaluated as described in `conditionals.md`; this spec says **when**
they are evaluated and against which targets.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been compared with the running game yet (§20 says how). Section
numbers are referenced from other specs; keep them stable.

What this spec owns: §2–§14. What it only names as hooks (owned elsewhere): how an affliction
instance hits a character (`character-health.md` §5), explosions (`attacks-and-explosions.md`),
fires (`fire.md` §3.2), item use (`handheld-weapons.md`), particle emitters (`particles.md`),
sounds (`audio.md`), item spawning and removal queues (`game-loop.md` §3.7), required-item
matching (`RelatedItem`, future items spec; summary in §4.10), talents and skills (future
talent spec), scripted events (future events spec).

Related: `game-loop.md` (§3.3 item update, §3.6 status effect timing, §4.2 character update,
§8 random streams), `afflictions.md` (§5.4 affliction effects, §10 affliction templates),
`character-health.md` (§5 damage, §7 health update), `random.md` (§2 MT, §3 `Rand`),
`signals.md` (§7.3 connection effects), `doors.md` (§5.5), `fire.md` (§3.2),
`attacks-and-explosions.md` (§8), `handheld-weapons.md` (`<Use/>`), `conditionals.md`.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`.

## Sources

- `S/StatusEffects/StatusEffect.cs` (format, target validity, nearby search, condition
  evaluation, intervals, the apply pipeline, property writes, afflictions, spawning, the
  duration list, overrides)
- `S/StatusEffects/DelayedEffect.cs` (delay list)
- `C/StatusEffects/StatusEffect.cs` (sounds, particle emitters, Steam timeline, looping sounds)
- `S/Enums.cs` (`ActionType`)
- `S/Serialization/SerializableProperty/SerializableProperty.cs` (property registry by
  name, reads, writes, conversions, fast paths)
- `S/Serialization/XMLExtensions.cs` (`ParseToObject`, vector/colour parsing)
- `S/Serialization/ISerializableEntity.cs`
- `S/Items/Item.cs` (`ApplyStatusEffects`, `ApplyStatusEffect` target building, property
  objects, effect lists, overrides, `SetCondition`/OnBroken, update hooks, `Tags`)
- `S/Items/Components/ItemComponent.cs` (component effect lists, `inheritstatuseffectsfrom`,
  `ApplyStatusEffects`, user handling, `Name`)
- `S/Items/Components/ItemContainer.cs` (containable effects, OnInserted/OnRemoved,
  auto-inject)
- `S/Items/RelatedItem.cs` (`<RequiredItem>`, `<Containable>` effects)
- `S/Items/ItemEventData.cs`, `V/Items/Item.cs`, `C/Items/Item.cs` (apply-status-effect
  network event)
- `S/Characters/Character.cs` (`ApplyStatusEffects`, update order, OnDamaged/OnDeath/OnSpawn,
  speed and health multipliers, `Oxygen`, `IsDead`)
- `S/Characters/Limb.cs` (`ApplyStatusEffects`, limb update)
- `S/Characters/Health/Afflictions/Affliction.cs`, `AfflictionPrefab.cs`,
  `S/Characters/Health/CharacterHealth.cs` (affliction effects, shared instances)
- `S/Characters/Attack.cs`, `S/Map/Explosion.cs`, `S/Map/FireSource.cs`,
  `S/Items/Components/Projectile.cs`, `S/Items/Components/Holdable/MeleeWeapon.cs`,
  `RepairTool.cs`, `Throwable.cs`, `RangedWeapon.cs`, `S/Items/Components/Repairable.cs`,
  `Wearable.cs`, `Door.cs`, `Deconstructor.cs`, `Growable.cs`, `GeneticMaterial.cs`,
  `Signal/Connection.cs`, `Signal/CustomInterface.cs`, `Power/Powered.cs`,
  `S/Characters/Ragdoll.cs`, `S/Characters/AI/EnemyAIController.cs`,
  `S/Characters/AI/LatchOntoAI.cs`, `S/Characters/Talents/Abilities/CharacterAbilityApplyStatusEffects*.cs`,
  `S/Events/EventActions/StatusEffectAction.cs`, `S/Map/Levels/LevelObjects/LevelTrigger.cs`
  (call sites, §3.2)
- `Libraries/BarotraumaLibs/BarotraumaCore/Utils/Identifier.cs`, `MathUtils.cs`
  (`NearlyEqual`), `Extensions/StringExtensions.cs` (`IsTrueString`)

Install data: every `<StatusEffect>` in `Content/` (2 908 elements in 629 files; survey
figures in §2 and §16 come from a script over the install, not from the source).

---

## 1. Terms and state

### 1.1 Terms

- **Effect**: one loaded `<StatusEffect>` (or `<StatusEffectOverride>`) element.
- **Owner**: what holds the effect and asks it to run: an item component, a character, a
  limb, an affliction prefab effect, an attack, a containable rule, a connection, an event
  action, a talent ability, a level trigger.
- **Entity**: the entity passed as "the one executing the effect" (an item, a character;
  sometimes null). Used for position, hull, interval keys, required items, the duration
  entry, spawn and fire placement.
- **Target**: a property bag the effect acts on: an item, an item component, a character, a
  limb, a hull, a structure, (client) a particle emitter's properties. Every target
  exposes properties by name (§6).
- **User**: the character blamed for the effect (attacker for afflictions, healer for
  medical skill, owner of spawned projectiles). Stored **on the effect object** (§1.2).
- **Application**: one call into the effect with an action type, a delta time, an entity,
  target(s) and an optional world position.

### 1.2 Instances and their mutable state

Effects are objects with state, and who shares an object matters:

| Owner | Instance per |
|---|---|
| item component (incl. inherited lists), connection effects, containable rules, item overrides, item attacks | **item instance** (each item builds its own components from the prefab element) |
| character, limb, limb attack | character instance (limb: per limb) |
| affliction prefab effects (`<Effect>` / `<PeriodicEffect>` children) | **affliction prefab** — shared by every character with that affliction |
| talent abilities | ability instance (per character talent) |
| event actions | event action instance |

State kept on the object (all reset only by reloading the owner):
- `disabled`: set by one-shot (§5.6) and by override reset (§2.12);
- `lifetime timer` (§5.6), one per object, **not** per entity;
- `interval timers`: map entity → remaining seconds (§5.5);
- `user` (§1.1): overwritten by every caller that sets one and **never cleared**; later
  applications without a new user keep blaming the previous one; afflictions of the
  effect get the same source;
- `attack multiplier` (set around one application by item components, §4.2);
- `source body` (set by limb and character callers before applying; read by item spawns);
- client: sound channel, looping state, last sound, failed-animation set.

Consequences of sharing: an affliction-prefab effect with `oneshot` disables itself for
**every** character; its `lifetime` runs down across all characters; its `user` is the
source of whichever affliction applied it last.

---

## 2. Content format

### 2.1 Where effects are declared

| Parent element | Owner / notes |
|---|---|
| any item component element (`<Holdable>`, `<LightComponent>`, …) | that component; the effect list is keyed by action type |
| `<StatusEffectOverride>` directly under `<Item>` | override (§2.12) |
| `<Containable>` / slot rules of `<ItemContainer>` (`RelatedItem`) | containable rule (§4.3) |
| `<input>`/`<output>` of `<ConnectionPanel>` | connection effects, applied as OnUse (`signals.md` §7.3) |
| `<Character>` root | character (`statuseffect` child) |
| `<Limb>` in a ragdoll | limb |
| `<Attack>` (limbs, melee weapons, projectiles, explosions, level triggers) | attack (§3.2) |
| `<Effect>` / `<PeriodicEffect>` in an affliction | affliction prefab (`afflictions.md` §3–§4) |
| `<StatusEffectAction>` in a scripted event | event action |
| talent ability elements (`<StatusEffects>` lists) | talent ability (`OnAbility`) |
| level object triggers (`<Trigger>`) | level trigger |

Vanilla parent counts (survey): meleeweapon 353, projectile 290, holdable 275, limb 236,
affliction `effect` 190, attack 156, itemcontainer 144, throwable 125, containable 125,
lightcomponent 107, statuseffectaction 103, character 98, …, `periodiceffect` 29.

An item-component `inheritstatuseffectsfrom="<ComponentName>"` copies the named sibling
component's effect lists by reference (case-insensitive name match among components created
**before** it); the inheriting component's own lists are then extended by its own
`<StatusEffect>` children. The item's merged per-type lists skip inheriting components to
avoid duplicates. An unknown component name → error, nothing inherited.

### 2.2 Delayed or plain

An element with a `delay` **or** a `delaytype` attribute (present at all, any value) loads as a
**delayed effect** (§9); otherwise as a plain effect. A delayed effect is a plain effect plus
a delay; everything below applies to both unless §9 says otherwise.

### 2.3 Effect attributes

Attribute names are case-insensitive. "Alias" = alternative attribute read when the first is
absent. Bool parsing is the shared XML bool reader (`xml-reading.md`).

| Attribute (aliases) | Type | Default | Meaning |
|---|---|---|---|
| `type` | ActionType (§3), case-insensitive | **OnActive** | when the effect runs. Unknown value → error, type stays OnActive. Not allowed on overrides (warning, ignored) |
| `target` (`targettype`) | comma list of target types (§4.0) | none | which targets; each unknown name → error and skipped. Empty set → "safe error" (logged once), and the effect then **has no target type flags** — the warning text says "This" is assumed, but nothing sets it (§15.1) |
| `targetnames` (`targets`, `targetidentifiers`, `targettags`) | identifier list | none | target filter (§4.8). First present attribute in this order wins |
| `targetlimb` (`targetlimbs`) | comma list of limb types | none | limb filter; names parsed case-insensitively, unknown names silently dropped; empty result → none |
| `targetslot` | int | −1 | inventory slot filter for Contained targets of items (§4.1) |
| `targetitemcomponent` | identifier | empty | component filter (§4.8, §6.7) |
| `targetparticleemitter` | identifier | empty | **[client]** retarget to a particle emitter of the component (§12.3); the server skips such effects entirely |
| `targetcontainedrecursively` | bool | false | Contained also reaches items inside contained items, recursively |
| `range` | float px | 0 | radius for Nearby targets (§4.9). If the effect has neither Nearby target type (or is an override), `range` is **also** a property effect (§2.4) |
| `offset` | Vector2 px | 0,0 | added to the effect position (§5.4) |
| `offsetcopiesentitytransform` | bool | false | scale/flip/rotate the offset with the executing item (§5.4) |
| `randomoffset` | float px | 0 | random displacement radius bound (§5.4) |
| `duration` | float s | 0 | > 0: duration effect (§8) |
| `delay` | float s | (1.0 when only `delaytype` is given) | §9 |
| `delaytype` | `Timer` / `ReachCursor` | Timer | `ReachCursor` is unsupported: warning at load, behaviour §9.4 |
| `interval` | float s | 0 | > 0: run at most once per interval per entity (§5.5) |
| `randomizeinitialinterval` | bool | false | §5.5 |
| `lifetime` | float s | 0 | > 0: total time budget of the object (§5.6) |
| `oneshot` | bool | false | runs once, then disabled (§5.6) |
| `disabledeltatime` | bool | false | values are per application instead of per second (§6.4, §7.1) |
| `setvalue` | bool | false | property effects assign instead of add (§6.4); afflictions not stacked (§7.2) |
| `stackable` | bool | **true** | only meaningful with `duration` (§8.1) or `delay` (§9.2) |
| `resetdurationwhenreapplied` | bool | true | §8.1 |
| `checkconditionalalways` | bool | false | re-check conditions every tick for duration and delayed entries (§8.2, §9.3) |
| `conditionalcomparison` (`comparison`) | `And` / `Or` | **Or** | how the `<Conditional>` children combine (`conditionals.md` §5) |
| `statuseffecttags` (`tags`) | identifier list | empty | tags of this effect, read by `HasStatusTag` (`conditionals.md` §4.7). See §2.4 for the `tags` ambiguity |
| `settags` | string | — | property effect on the target's `Tags` (§6.5) |
| `onlyinside` / `onlyoutside` | bool | false | target must be inside / outside a hull (§4.8) |
| `onlysharedhull` | bool | false | Nearby targets must share the hull of the effect position (§4.9) |
| `onlyplayertriggered` (`onlywhendamagedbyplayer`) | bool | false | OnDamaged on characters/limbs only when the last attacker is a player (§4.4) |
| `allowwhenbroken` | bool | false | item effects also run when the item's condition is 0 (§4.1, §4.2) |
| `requiredafflictions` (`allowedafflictions`) | comma list | — | legacy form of `<RequiredAffliction>` with min strength 0 |
| `severlimbs` (`severlimbsprobability`) | float, clamped 0..1 | 1 if a `<SeverLimb>`/`<BreakLimb>` child exists, else 0 | §11.5 |
| `allowbeheading` | bool | true | §11.5; may also be on the child; conflicting values → error, the child wins |
| `multiplyafflictionsbymaxvitality` | bool | false | §7.1 |
| `ignorefriendlyfirerestrictions` | bool | false | passed to the damage call (§7.2) |
| `cangivemedicalskill` | bool | true | §7.4 |
| `randomcondition` | Vector2 (min,max) | 0,0 | item targets: condition gets a random value (§6.6) |
| `spawnitemrandomly` / `spawncharacterrandomly` | bool | false | pick one spawn entry at random (§10) |
| `eventtargettag` / `evententitytag` / `eventusertag` | identifier | `statuseffecttarget` / `statuseffectentity` / `statuseffectuser` | tags given to targets / entity / user in triggered scripted events (§11.8) |
| `unlockrecipes` (`unlockrecipe`) | identifier set | empty | §11.9 |
| `identifier` | identifier | empty | names the effect for overrides (§2.12) |
| `playsoundonrequireditemfailure` | bool | false | **[client]** §12.1 |
| `forceplaysounds` | bool | false | **[client]** §12.1 |
| `sound` (as attribute) | — | — | error ("use a child element"); not a property |

`targetlimb` vs `targetlimbs`: both read (first non-null wins). Note the field-name rule of
§2.4: the attribute name `targetlimbs` is also excluded from property effects, `targetlimb` by
its explicit case.

### 2.4 Which attributes become property effects

Every attribute not consumed above may be a **property effect**: "change the target's
property with this name". The classification, in attribute order:

1. Skipped (never property effects): `type`, `target`, `targettype`, `targetnames`, `targets`,
   `targetidentifiers`, `targettags`, `severlimbs`, `allowbeheading`, `targetlimb`, `delay`,
   `interval`, `allowedafflictions`, `requiredafflictions`, `conditionalcomparison`,
   `comparison`, `sound`, `oneshot`.
2. `range`: a property effect only if the effect is an override or targets neither
   NearbyCharacters nor NearbyItems.
3. `tags`: a property effect (item tags) only if `duration` ≤ 0 **or** `setvalue` is true;
   otherwise it is only the effect's own tag list (it is always also read as the effect's tags
   when `statuseffecttags` is absent — so a non-duration effect with `tags="x"` both tags
   itself **and** sets the target's tags). A warning is logged when such an effect targets
   UseTarget.
4. `settags`: always a property effect, renamed to `tags`.
5. Any other attribute whose name equals (case-insensitively) the name of a **public field**
   of the effect class is skipped. In 1.15.40.0 those names are: `identifier`, `isoverride`,
   `targetslot`, `propertyeffects`, `durationlist`, `checkconditionalalways`, `stackable`,
   `resetdurationwhenreapplied`, `interval`, `randomizeinitialinterval`,
   `targetcontainedrecursively`, `refundtalents`, `givetalentinfos`, `unlockrecipes`,
   `firesize`, `targetlimbs`, `severlimbsprobability`, `severlimbscount`, `sourcebody`,
   `onlyinside`, `onlyoutside`, `onlysamehull`, `onlywhendamagedbyplayer`,
   `allowwhenbroken`, `attackmultiplier`, `ignorefriendlyfirerestrictions`,
   `reduceaffliction`, `cangivemedicalskill`, `duration`.
6. Everything else **is** a property effect, including attributes that are also read as
   settings because they are not public fields: `disabledeltatime`, `setvalue`, `lifetime`,
   `offset`, `randomoffset`, `offsetcopiesentitytransform`, `randomcondition`, `delaytype`,
   `statuseffecttags`, `targetitemcomponent`, `targetparticleemitter`, `onlysharedhull`,
   `onlyplayertriggered`, `multiplyafflictionsbymaxvitality`, `spawnitemrandomly`,
   `spawncharacterrandomly`, `event*tag`, `playsoundonrequireditemfailure`,
   `forceplaysounds`, `unlockrecipe`, and misspellings such as `checkconditionalways`
   (12 vanilla uses — the setting is **not** enabled by it). These are harmless as long as no
   target has a public property of that name (none does in vanilla classes; mods' plugin
   components could). Abyssal must keep them in the property-effect list so that a target
   class that has such a property is changed exactly as in the original.

The property effect list keeps attribute order. Its value is parsed once at load (§6.1).
Vanilla property effect names (survey, uses): `condition` 514, `ison` 57, `speedmultiplier`
29, `oxygenavailable` 28, `showmessage` 25, `voltage` 22, `ignoresignals` 18, `snapped` 17,
`usehulloxygen` 14, `isactive` 14, `charge` 13, `hideface` 13, `reload` 13,
`checkconditionalways` 12 (typo, no-op), `indestructible` 12, `closingspeed` 12, `holdpos`
12, `handle1` 12, `holdangle` 12, `oxygen` 11, `dontcleanup` 10, `pressureprotection` 10,
`availablefuel` 10, `lowpassmultiplier` 9, `scale` 9, `obstructvisionamount` 8, `isopen` 8,
`healthmultiplier` 7, `soundrange` 7, and ~60 more with ≤ 6 uses (full list: §16.9).

### 2.5 Child elements

Names are case-insensitive. Unknown children are offered to loaded plugins (the Home &
Harbor DLC can register effect actions); otherwise ignored silently.

| Child | Effect | § |
|---|---|---|
| `<Explosion …>` | explosion at the effect position, each application (several allowed) | 11.1 |
| `<Fire size="S">` | fire of width S (default 10) | 11.2 |
| `<Use>` / `<UseItem>` (`itemcomponent`, `dependeditemcomponent`, `getuserfromparentinventory`) | use item targets; count = number of such children; the **last** child's attributes win | 11.3 |
| `<Remove>` / `<RemoveItem>` | queue item targets for removal | 11.4 |
| `<DropContainedItems>` | drop contents of item targets / inventories of character targets | 11.4 |
| `<DropItem>` | drop item targets | 11.4 |
| `<RemoveCharacter moveitemstocontainer="id">` | remove character targets | 11.4 |
| `<SeverLimb>` / `<BreakLimb>` (`count` default −1, `allowbeheading`) | sever limbs | 11.5 |
| `<HideLimb duration="s">` | hide limbs (default 0 s) | 11.5 |
| `<RequiredItem>` / `<RequiredItems>` | required item rule (RelatedItem); one with no identifiers → error, skipped | 4.10 |
| `<RequiredAffliction>` / `<RequiredAfflictions>` (`identifier` or `type` list, `minstrength` 0) | OnDamaged filter | 4.4 |
| `<Conditional …>` | conditions (`conditionals.md`); several elements concatenate | 5.2 |
| `<Affliction identifier amount|strength probability multiplybymaxvitality dividebylimbcount penetration>` | affliction template | 7 |
| `<ReduceAffliction identifier|type amount|strength|reduceamount>` | reduction | 7.4 |
| `<SpawnItem>` | item spawn entry | 10.1 |
| `<SpawnCharacter>` | character spawn entry | 10.2 |
| `<AddTag tag>` / `<RemoveTag tag>` | item tag edits (empty tag ignored) | 11.7 |
| `<TriggerEvent identifier>` (+ inline `<ScriptedEvent>` children) | queue scripted events; unknown identifier silently skipped | 11.8 |
| `<GiveTalentInfo talentidentifiers giverandom>` | unlock talents (empty list → ignored) | 11.6 |
| `<RefundTalents>` | +1 talent refund point | 11.6 |
| `<AITrigger state duration probability mindamage allowtooverride allowtobeoverridden>` | enemy AI state change | 11.6 |
| `<TalentTrigger effectidentifier>` | fire `OnStatusEffectIdentifier` talents | 11.6 |
| `<EventTarget eventidentifier tag>` | add targets to a running scripted event | 11.8 |
| `<GiveExperience amount>` | experience | 11.6 |
| `<GiveSkill skillidentifier amount triggertalents usedeltatime proportional alwayshownotification>` | skill increase | 11.6 |
| `<TriggerAnimation type filename|file|path priority expectedspecies>` | temporary animation | 11.6 |
| `<ForceSay message sayinradio evenifcantspeak>` | make the target speak | 11.6 |
| `<Sound …>` | **[client]** sound | 12.1 |
| `<ParticleEmitter …>` | **[client]** emitter | 12.2 |
| `<SteamTimelineEvent title description icon>` | **[client]** Steam timeline marker (each attribute required, error if empty) | 12.4 |

`<Conditional>` children may appear anywhere among the children; order among conditionals is
document order (it matters only for short-circuiting, `conditionals.md` §5).

Vanilla child counts (survey): sound 1294, conditional 1015, particleemitter 873, affliction
725, spawnitem 486, reduceaffliction 322, remove 280, explosion 274, requireditem 73,
triggeranimation 45, hidelimb 40, use 39, removeitem 34, requiredaffliction 31,
spawncharacter 26, giveskill 14, aitrigger 12, triggerevent 9, removecharacter 8,
steamtimelineevent 7, requiredafflictions 6, fire 6, eventtarget 4, dropcontaineditems 3,
breaklimb 2, giveexperience 2, givetalentinfo 2, talenttrigger 1, refundtalents 1. `clear`
(45) appears only inside character variant files and is consumed by the variant merge, not
by the effect.

### 2.6 Afflictions and reductions (load)

- `<Affliction>`: the prefab is looked up by `identifier`; unknown → error, child skipped.
  Legacy `name` → error, then a case-insensitive lookup by display name. A template instance
  is created with strength = `amount`, else `strength`, else 1 (**not clamped**), then
  `probability` (1), `multiplybymaxvitality` (false), `dividebylimbcount` (false),
  `penetration` (0) are set (`afflictions.md` §10).
- `<ReduceAffliction>`: key = `identifier`, else `type` (an affliction identifier **or**
  affliction type); amount = `amount`, else `strength`, else `reduceamount`, else 1. The key
  must match some prefab's identifier or type at load, else error and skipped. Legacy `name`
  → error, but the entry is still added with the name as key.

### 2.7 `<SpawnItem>` attributes

| Attribute | Default | Notes |
|---|---|---|
| `identifier` (`identifiers`) | — | single prefab identifier; empty → error; unknown → error and the entry is dropped. Legacy `name` → error, lookup by display name or tag |
| `spawnposition` | This | This, ThisInventory, SameInventory, ContainedInventory, Target |
| `spawnifinventoryfull` | false | |
| `spawnifnotininventory` | false | SameInventory only |
| `spawnifcantbecontained` | **true** | |
| `impulse` (`launchimpulse`, `speed`) | 0 | |
| `condition` | 1, clamped 0..1 | fraction of max condition |
| `inheritcondition` | false | |
| `rotation` | 0 (degrees) | |
| `count` | 1 | sets both min and max |
| `mincount` / `maxcount` | `count` | min > max → warning (and a throw at spawn time, §10.1) |
| `probability` | 1 | |
| `spread` | 0 px | |
| `aimspread` | 0 (degrees) | |
| `equip` | false | |
| `rotationtype` | This if `rotation` ≠ 0, else Target | None, This, Target, Limb, MainLimb, Collider, Random; legacy `Fixed` = This |
| `inheriteventtags` | false | |

### 2.8 `<SpawnCharacter>` attributes

`speciesname` (empty → error, entry dropped), `count` 1, `transferbuffs` false,
`transferafflictions` false, `transferinventory` false, `totalmaxcount` 0, `stun` 0 (int),
`afflictiononspawn` empty, `afflictionstrength` 1 (int), `transfercontrol` false,
`removepreviouscharacter` false, `spread` 0, `offset` 0,0, `inheriteventtags` false,
`inheritteam` false, `forcefriendlywithgroup` empty. These are read through the generic
property reader (unknown attributes ignored).

### 2.9 `<AITrigger>` attributes

`state` (AI state, default Idle), `duration` 0 (0 = permanent), `probability` 1,
`mindamage` 0, `allowtooverride` true, `allowtobeoverridden` true. Read through the property
reader. Behaviour after launch belongs to the enemy AI spec.

### 2.10 Values

See §6.1 for how a property effect's string value becomes a typed value.

### 2.11 Load errors

All load problems listed above are console errors or warnings; loading continues and the
effect is kept (with the faulty part skipped). The package-level policy (whether such an
error refuses the package) is `content-packages.md` §6.

### 2.12 Overrides (`<StatusEffectOverride>`)

- Declared directly under an `<Item>` (e.g. ammunition), with a required `identifier`
  (missing → error, ignored; duplicate identifier in the same item → error, first kept).
- Loaded like an effect but: type and targets are not read (`type` → warning), it starts
  **disabled**, and attribute `range` is always a property effect.
- When an item applies one of its own effects that has a non-empty `identifier`, it looks for
  an override with that identifier: first in the items it contains (direct contents, in
  inventory order), then in the contents of each linked item (link order, skipping itself).
  The first match is used **instead of** the original: on first use it copies the original's
  action type, target types, target component, target identifiers and target particle
  emitter, and enables itself.
- When the overriding item is removed from its container, all its overrides are reset
  (disabled, re-initialised on next use).
- No vanilla content uses overrides (survey: 0).

---

## 3. Action types

### 3.1 Values

| Value | Name | | Value | Name |
|---|---|---|---|---|
| 0 | Always | | 16 | OnDamaged |
| 1 | OnPicked | | 17 | OnSevered |
| 2 | OnUse | | 18 | OnProduceSpawned |
| 3 | OnSecondaryUse | | 19 | OnOpen |
| 4 | OnWearing | | 20 | OnClose |
| 5 | OnContaining | | 21 | OnSpawn |
| 6 | OnContained | | 22 | OnSuccess |
| 7 | OnNotContained | | 23 | OnAbility |
| 8 | OnActive | | 24 | OnInserted |
| 9 | OnFailure | | 25 | OnRemoved |
| 10 | OnBroken = **OnDeath** | | 26 | OnDeconstructing |
| 11 | OnFire | | 27 | OnDeconstructed |
| 12 | InWater | | 28 | Undefined (overrides before init) |
| 13 | NotInWater | | 29 | OnEquippedAsProsthetic |
| 14 | OnImpact | | 30 | OnTreatment |
| 15 | OnEating | | 31 | OnLatched |

`OnDeath` is an alias of `OnBroken`: `type="OnDeath"` and `type="OnBroken"` are the same
list. The enum has **33 names**; the network writes the type as a ranged integer over
`0 .. names − 1 = 32` (§14.1).

Vanilla type counts (survey): OnUse 381, (none → OnActive) 335, OnFailure 307, OnBroken 287,
OnActive 226, OnSevered 215, OnImpact 192, OnSuccess 156, OnWearing 113, OnDamaged 111,
OnSecondaryUse 100, Always 75, OnContaining 69, OnSpawn 64, OnNotContained 49, OnAbility 49,
InWater 47, OnFire 47, OnDeconstructed 22, OnDeath 20, OnPicked 18, OnTreatment 9,
NotInWater 5, OnContained 4, OnRemoved 4, OnDeconstructing 3.

### 3.2 Where each type fires

"dt" = the caller's update delta time (the fixed step in the simulation); "1" = delta time
1.0. "Authority" = single player or server (not a multiplayer client). "Both" = no network
guard: clients run it locally too (their results are corrected by server state where the
state is synced). Stages per `game-loop.md`. Only effects whose `type` equals the requested
type run; each owner's lists are keyed by type.

**Items** (entity = the item unless noted):

| Type | When | dt | Who | Notes |
|---|---|---|---|---|
| Always | item update, every tick | dt | both | character = owner of the character inventory the item is in; not gated by condition |
| OnContained / OnNotContained | item update, right after Always | dt | both | by whether the item has a parent inventory |
| OnActive | each active component's update | dt | both | generic component update and most components (list below); components update only while active and not broken. Powered components: only with no power use or voltage > min voltage. Vent: only with oxygen flow > 0. PowerContainer: only with charge > 0. Holdable: only while active (equipped in one of its own slot combinations) with an enabled body, character = picker/owner (`holdable.md` §4.1); melee weapons and throwables only while in a hand. Light component: before its visibility checks, so a lit flare in a pocket keeps burning (`light-component.md` §5.1) |
| InWater / NotInWater | item update, after the components, only if the item has such effects (component effects count) and condition > 0; "in water" as defined below the table | dt | both | character = root inventory owner; condition writes go through the setter (ignored on multiplayer clients) |
| OnUse | item use succeeded (component `Use` returned true) | dt | both | character, user, target limb, use target from the use call (`handheld-weapons.md`) |
| OnSecondaryUse | secondary use | dt | both | user = character = use target |
| OnUse (wires) | a signal ≠ "0" (non-empty) arrives at a connection with effects (`signals.md` §7.3) | fixed step (1 for PowerTransfer) | both | skipped for broken items |
| OnSuccess / OnFailure | skill-roll results: repair tool use (dt), medical treatment (1), repair QTE (1), melee/projectile hit (1), connection panel failure (1), ranged weapon failure (1), auto-inject (1) | | mostly authority + network event (§14.2) | conditional type OnSuccess when `Range(0, 0.5) < degree of success` (treatment, projectile), etc. |
| OnTreatment | after OnSuccess/OnFailure and OnUse when applied from the health interface | 1 | authority + network event | |
| OnPicked | after a successful pick/select; door without access; planter planting, uprooting and emptying (`growables.md` §4.4, §9.3) | 1 | both | |
| OnWearing | each tick a worn wearable updates: every component of the item except **other** wearable components; genetic material equip once | dt / 1 | both | character = the wearer |
| OnContaining | containable rules each tick of the container's update (§4.3) | dt | both | |
| OnInserted / OnRemoved | containable rules on insert / removal (§4.3) | 1 | both | not while loading or already applied |
| OnBroken | condition crosses from > 0 to 0, **inside the condition write** that caused it (any writer: effects, overvoltage, relay overvoltage, water, fire, explosions, EMP, attacks, repair) | 1 | both (clients via the condition network update) | character null; runs after the components' "item broken" hooks, before the writer continues — so its conditionals see the state at the moment of the write (e.g. the reactor's `AvailableFuel > 1` before the meltdown breaks the rods, `reactor.md` §8.2) |
| OnDamaged | the item's attack entry point only (`repair.md` §1.4: melee, projectiles, creature attacks, level triggers, creatures damaging items): damage ≥ prefab `ondamagedthreshold`, even when the setter changed nothing (already broken, weld absorbed it) — but not for `Indestructible` or `InvulnerableToDamage` items, which return before any of it | 1 | both | **never** for explosions, EMP, fire, water, overvoltage, impacts or effect `condition` writes |
| OnImpact | body impact above impact tolerance and the impact-damage probability roll passes; projectile hits | 1 | authority + network event | |
| OnFire | fire in range (per tick, dt; `fire.md`); explosion within half range with fire effects (1) | dt / 1 | authority; network event when the item breaks | |
| OnSpawn | end of item initialisation | 1 | both | |
| OnOpen / OnClose | a door's state is set (not when the motion ends) | 1 | authority or network branch | `doors.md` |
| OnProduceSpawned | on the produce item after a plant spawns it (`growables.md` §8) | 1 | authority | |
| OnDeconstructing / OnDeconstructed | deconstructor progress (dt) / completion (1) | | authority | applied to the deconstructor, the item and the linked character |
| OnEquippedAsProsthetic | prosthetic equipped | 1 | both | |
| OnSevered | prosthetic unequipped; genetic material unequipped; genetic material moved with a despawned body | 1 | both | |
| OnEating | an enemy eats the item | dt | authority | |

**Item in water** (the InWater/NotInWater choice and the `InWater` property read by
conditionals). Checked only for items that have InWater/NotInWater effects or an enabled
physics body; otherwise the stored flag keeps its last value. The item is in water when:
1. it is **not** inside a waterproof container chain: any container up the chain whose
   item has `waterproof="true"` (an `<Item>` attribute; vanilla: `suppliescabinet`,
   `steelcabinet`, `mediumsteelcabinet`, `mediumwindowedsteelcabinet`,
   `securesteelcabinet`, `medcabinet`, `toxcabinet`, `coilgunammoshelf`,
   `explosivecrate`, `chemicalcrate`, `mediccrate`, `unitloaddevice`,
   `magneticsuspensioncrate`, `clowncrate` and some variants) keeps it dry; an item in
   such a container with no NotInWater effects stops checking;
2. and either it has no hull (outside the submarine), or its hull's water volume > 0 and
   its sub-local position (centre) is below the hull's **simulated** surface: the eased
   surface of `game-loop.md` §3.1 step 8 (moves toward the water level with factor
   10 × dt, a depth under 1 px counts as 0), not the instantaneous level. So after a
   hull floods quickly the effects start up to a few ticks late, and they stop when the
   water volume reaches 0 even if the eased surface has not dropped yet.

Vanilla `condition` drains (per second, dt applied): `engine`, `largeengine` 1.0;
`navterminal`, `shuttlenavterminal`, `battery`, `supercapacitor`, `ethanolpowergenerator`,
`fabricator`, `medicalfabricator`, `deconstructor`, `op_researchterminal` 0.5; `reactor1`
0.5 with `<Conditional condition="gt 10"/>` (stops at 9.993959 after 10 801 ticks);
`junctionbox`, `junctionbox_tutorial`, `powerdistributor` 0.25 with `voltage gt 0.1`
(`power.md` §7.6); turret loaders 0.25; `sodium`, `potassium`, `lithium`, `saltbulb` and
two traitor bombs: condition := 0 after a delay while still in water (they explode).
Wrecked variants inherit them. f32 per tick: 0.25 → 0.004166667 (100 → 0 in 24 004
ticks), 0.5 → 0.008333334 (12 001 ticks), 1.0 → 0.016666668 (6000 ticks).

**Characters** (entity = the character):

| Type | When | dt |
|---|---|---|
| Always | character update, every tick, **also when dead** | dt |
| InWater / NotInWater | character update, after the dead check, by the ragdoll's in-water state | dt |
| OnActive | right after InWater/NotInWater | dt |
| OnDamaged | a hit dealt damage > 0 (after the last-damage record is set); then the hit limb's OnDamaged | 1 |
| OnDeath (= OnBroken) | in `Kill`, after the dead flag is set; clients only for network kills | 1 |
| OnSpawn | end of the character constructor | 1 |
| OnSevered | a limb is severed (limb first, then character) | 1 |
| OnImpact | ragdoll impact above tolerance | 1 |
| OnEating | an enemy eats (target limb = mouth, use target = the food) | dt |
| OnLatched | latch AI each tick while attached | dt |

Characters additionally cascade (§4.4): applying type T to a character also applies T to
every limb (except OnDamaged and OnSevered) **if the character has effects of type T**, and
for every type except OnActive applies the afflictions' effects of type T with delta time 1
(`afflictions.md` §5.4).

**Limbs** (entity = the character): Always then OnActive in each limb update (ragdoll stage,
dt); OnDamaged for the hit limb (1); OnSevered (1). Limb effects can therefore run twice per
tick (own update + character cascade).

**Afflictions**: OnActive per tick with dt for the active effect; periodic effects with 1;
other types via the character cascade with 1 (`afflictions.md` §5.4).

**Attacks** (limb attacks, melee, projectiles, explosions, level triggers, engine
propellers): the conditional type (OnSuccess if damage > 0, else OnFailure) and OnUse; when
the target character is dead, OnEating replaces OnUse and the conditional type is skipped.
Explosions apply their attack's effects as OnUse, Always, then InWater or NotInWater
(by whether the explosion is underwater), delta time 1, per hit limb (owned by
`attacks-and-explosions.md`).

**Other**: talents (`OnAbility`, delta time = time since the ability's last interval update,
else 1); scripted event `StatusEffectAction` (each effect once with its own type, delta time
= event update dt; NearbyCharacters effects are applied to each nearby character separately);
level triggers (stop at the first OnBroken effect in their list); salvage missions (1).

### 3.3 Order inside the tick

Owned by `game-loop.md` §3.6 (which stage applies which type, and that duration and delay
lists are processed in `TickSet::StatusEffects`). This spec adds:
- an application is synchronous: everything in §5.3 happens inside the caller's stage,
  except list-processed parts (§8, §9) and queued spawns/removals (`game-loop.md` §3.7);
- nested applications happen immediately (e.g. a property write breaks an item → its
  OnBroken effects run inside the write).

---

## 4. Target selection

### 4.0 Target types

| Flag | Value | Meaning (per owner below) |
|---|---|---|
| This | 1 | the owner entity (item: item + all components; limb: the limb; character: the character) |
| Parent | 2 | item: the container item (all its property objects); attack: the attacker |
| Character | 4 | the character involved (user, wearer, the character itself) |
| Contained | 8 | contained items (property objects of each) |
| NearbyCharacters | 16 | §4.9 |
| NearbyItems | 32 | §4.9 |
| UseTarget | 64 | the entity the item/attack is used on |
| Hull | 128 | the entity's current hull |
| Limb | 256 | a limb (the given one, or by `targetlimbs`) |
| AllLimbs | 512 | all limbs |
| LastLimb | 1024 | the last limb matching `targetlimbs` (characters/limbs only) |
| LinkedEntities | 2048 | items only: linked entities |
| LinkedItemComponent | 4096 | items only: the matching component of each linked item |
| ParentLinkedItemComponent | 8192 | items only: as above, for the container's links |
| Undefined | 16384 | overrides before initialisation |

Vanilla target sets (survey): This 1780, Character 457, UseTarget 338, Contained 122,
Character+This 46, Limb 40, NearbyCharacters 30, This+UseTarget 27, LastLimb 16, Limb+This
13, none 11, Character+Contained 6, NearbyItems 4, Hull(+This) 6, Contained+This 3, Parent 2,
NearbyCharacters+This 2, LinkedEntities(+This) 4, Contained+UseTarget 1.

### 4.1 Item owner (the item applies one effect)

Inputs: action type, dt, optional character, optional limb, optional use target, a
"network event" flag, a "check condition" flag, an optional world position.

1. Resolve the active effect (override, §2.12).
2. **Interval gate** with the item as key (§5.5): waiting → stop.
3. **[server]** effects with a target particle emitter → stop.
4. If not a network event and "check condition" is set: item condition is 0 and the effect
   is neither `allowwhenbroken` nor OnBroken → stop. (The usual multi-effect entry point
   passes "check condition" = false; components do their own broken check, §4.2.)
5. Type mismatch → stop.
6. `hasTargets` = (the effect has no target identifiers).
7. Collect targets in this order:
   1. **Contained**: for each contained item (direct contents of all the item's containers,
      or recursively if `targetcontainedrecursively`): skip it if the effect has target
      identifiers and neither its prefab identifier nor any of its tags is listed; skip it if
      `targetslot` ≥ 0 and it is not in that slot of the item's own inventory; otherwise
      `hasTargets` = true and add its property objects (§4.11).
   2. **Nearby** (either flag): add the nearby search around the item's world position
      (§4.9); `hasTargets` = true if the list is non-empty after this step.
   3. **UseTarget**: if a use target is given and it has properties: add it,
      `hasTargets` = true.
   4. **Linked** (any of the three flags): the link list is the item's own links, or the
      container's links if ParentLinkedItemComponent is set and the item is in a container.
      For each linked entity: an item → with a component flag, add its first component whose
      name equals `targetitemcomponent` (if any); without, add all its property objects;
      a non-item with properties (structures, hulls…) → add it unless only
      LinkedItemComponent is set. Linked targets do **not** set `hasTargets`.
8. If `hasTargets` is false → stop. (So an item effect with target identifiers and only
   This/Hull/Character/Linked targets never runs; §15.)
9. Continue adding:
   1. **Hull**: the item's current hull, if any.
   2. **This**: all property objects of the item.
   3. With a character given: **Character** → the character, except for OnContained
      inside a character inventory, where the inventory's owner is added instead;
      **AllLimbs** → all the character's limbs; **Limb** with no limb given and
      `targetlimbs` set → every limb of the character whose type is listed.
   4. **Limb** with a limb given → that limb.
   5. **Parent**: if the item is in a container item → the container's property objects.
10. **[client]** If the effect targets a particle emitter: keep only component targets whose
    name equals `targetitemcomponent` and that own an emitter with that name; replace each
    by that emitter's properties (warning when missing).
11. Apply as a list (§5.2) with the item as entity.

LastLimb is not handled for items (ignored). Duplicates are possible (e.g. This + Contained
of itself is impossible, but Character + UseTarget can add the same character twice) and are
applied twice.

### 4.2 Item component owner

A component applying type T runs its own list for T (including inherited lists):
1. If the item's condition ≤ 0, skip effects that are neither `allowwhenbroken` nor OnBroken.
2. If a user is passed, set it on the effect (§1.2).
3. Set the effect's attack multiplier to the passed value (default 1) for this application;
   reset to 1 afterwards.
4. Character passed on = the given character, **except** when a user is given and the effect
   targets Character but not UseTarget: then the user (so melee weapons, projectiles and
   throwables hit their wielder with Character effects, not the victim).
5. Run §4.1 with "check condition" = false.
6. After the list: if any of the effects lowers the item's condition (a `condition` property
   effect with a negative value, or `setvalue` with value ≤ 0, or a negative `randomcondition`
   bound) and a user is given and T ≠ OnBroken, set that user on **all** OnBroken effects of
   all the item's components (so the breaker is blamed for the explosion).
7. **[client]** hint system notification (UI only).

### 4.3 Containable rules (`<Containable>` effects of an `ItemContainer`)

The container keeps, for each contained item, the effects of the **first** matching
containable rule of the slot (all matching rules' effects are kept, the first rule decides
position/hiding). Entity = the container item. Targets are built freshly per effect:
This → the container's property objects; Contained → the contained item's property objects;
Hull → the container's hull; Character → the owner of the inventory the container is in;
Nearby → search around the container. The rule's `excludebroken` (default true) and
`excludefullcondition` (false) skip contained items that are broken / at full condition.

Each tick of the container's update (only while the container component is active): for
every (contained item, effect): try OnActive, OnContaining and — if the container item has an
active (worn) wearable — OnWearing, all with dt. On insertion (not while the sub is loading,
not while initialising loaded items, not if the contained item already ran its insert
effects): OnInserted with delta time 1. On removal: OnRemoved with delta time 1, then the
contained item's overrides are reset.

### 4.4 Character owner

For each effect of type T in list order:
1. OnDamaged only: required afflictions must match the last attack result (§4.12); with
   `onlyplayertriggered` the last attacker must exist and be a player.
2. If the effect targets Nearby: targets = nearby search around the character; if any were
   found and the effect targets This or Character, add the character; apply once as a list
   (§5.2).
3. Else if a target limb was passed and the effect targets Limb: apply to that limb
   (single target, §5.1; the effect's source body = that limb's body).
4. Else if `targetlimbs` is set: for each listed limb type in order: AllLimbs → every
   non-severed limb of that type; else Limb → the first limb of that type (even if severed);
   else LastLimb → the last limb of that type that is neither severed nor hidden. Each one is
   a single-target application with the source body set.
5. Else if AllLimbs: every non-severed limb, one single-target application each.
6. Independently of 3–5: if (This or Character) and not Nearby → single-target application
   on the character.
7. Hull → the current hull (single target). UseTarget → the passed use target. Contained →
   one list application per item in the character's inventory (all items, any slot), with
   that item's property objects.

Then the cascade of §3.2 (limbs, afflictions). OnEating additionally reduces `damage`-type
afflictions on all limbs by `healthregenerationwhileeating × dt` first.

### 4.5 Limb owner

For each effect of type T (entity = the owning character):
1. **Interval gate** keyed by the character (§5.5).
2. Set source body = this limb's body.
3. OnDamaged filters as §4.4 step 1.
4. Nearby → search around the limb; apply once as a list (no self added).
5. Else `targetlimbs`: per listed type: AllLimbs → every non-severed limb of that type;
   Limb, Character or This → first limb of that type; LastLimb → last non-severed, non-hidden
   limb of that type.
6. Else AllLimbs → every non-severed limb.
7. Else Character → the character, with the limb's world position as the effect position.
8. Else This or Limb → this limb.

### 4.6 Affliction owner

`afflictions.md` §5.4: user = the affliction's source; Character → the character;
Limb → the affliction's limb; AllLimbs → all limbs as one list; Nearby → search around the
character. Entity = the character. Several flags → several applications in that order.
Instances are shared per prefab (§1.2).

### 4.7 Other owners

- **Attacks**: This/Character → the attacker's source limb (or the attacker), Parent → the
  attacker, Limb → the hit limb, AllLimbs → the target's limbs, UseTarget → the target
  entity (or the hit limb's character), Nearby → around the target, Contained → the
  attacker's inventory items. The attack sets the user (attacker) first. Details belong to
  `attacks-and-explosions.md`.
- **Repair tool** (OnUse/OnSuccess/OnFailure while fixing, entity = the tool, user = the
  wielder or the turret's user): each effect picks **one** target set, the first that applies:
  UseTarget → the hit item's property objects, plus the hit structure, plus the hit character;
  else Character → the user; else Limb → the hit limb; then the list entry (§5.2). Effects of
  the turret ammo's hit effects of the same type follow. **[client]** door weld progress bars
  read the `stuck` property effects (UI).
- **Projectile hit on a limb with an attack**: that limb attack's OnImpact effects are
  applied directly (`projectiles.md`).
- **Events**: an item target → its property objects; anything else → itself.

### 4.8 Target validity (per target, inside the apply entry points)

| Target kind | Rule |
|---|---|
| Item | `onlyinside` and no hull → invalid; `onlyoutside` and a hull → invalid; no identifiers → valid; identifiers contain `item` → valid; any listed identifier is a tag of the item → valid; else valid iff the prefab identifier is listed |
| Item component | same inside/outside test on its item; then if `targetitemcomponent` is set: the component must match it — by the component's instance `identifier` if that is non-empty, else by its **element name** (case-insensitive identifier compare); then identifiers: none → valid; `itemcomponent` listed → valid; item tag listed → valid; else prefab identifier listed |
| Character | inside/outside test on its hull; none → valid; `character` → valid; `monster` → valid iff not human and its group is not `human`; else valid iff its species name is listed |
| Structure | none → valid; `structure` → valid; prefab identifier listed → valid; else valid iff its name is listed (display name) |
| anything else (limbs, hulls, gaps, emitter properties) | none → valid; else valid iff its **name** is listed (limb name = limb params name; hull = `Hull`) |

Note that an Item target is valid regardless of `targetitemcomponent`; property writes then
skip properties owned by a targeted component (§6.7).

### 4.9 Nearby search

Only when `range` > 0 (else nothing is added). Centre = the given world position. With
`onlysharedhull`: the hull containing the centre (world-space hull search) is computed once.
- NearbyCharacters: every character in the global character list (list order) that is
  enabled, not removed, within range, valid (§4.8) and — with `onlysharedhull` — whose
  current hull equals that hull (both may be "none").
- NearbyItems: if the effect has exactly one target identifier and it is `powered`,
  `junctionbox` or `relaycomponent`: walk the global powered-component list in its order,
  each item at most once (skip if one of its components is already in the target list); else
  walk the global item list. Each item that is not removed, within range, valid and passes
  the hull test contributes **all** its property objects.
- Within range: `|dx| ≤ r` and `|dy| ≤ r` and `dx² + dy² < r²` (world positions; strict).

### 4.10 Required items (`<RequiredItem>`)

Checked against the **entity**: an item entity → the rule is checked with (no character,
that item); a character entity → (that character, no item); no entity or no rules → pass. All
rules must pass. Rule types (RelatedItem; default type from the element name: for
`requireditem` there is none, so a missing `type` is an error and the rule always passes):
- Contained: the entity item's own inventory holds a matching item (recursively through
  contained containers; `targetslot`, `excludebroken` default true, `excludefullcondition`;
  `matchonempty`/`requireempty` accept or require emptiness); no item → fail.
- Container: the entity item's container matches (no container, or a character → `matchonempty`
  or `requireempty`).
- Equipped: the character has a matching item equipped (no character → fail; none found →
  `matchonempty` or `requireempty`).
- Picked: the character's inventory (or only `targetslot`) holds a matching item; nothing at
  all there, or no inventory → `matchonempty` or `requireempty`; only other items → fail.
- With `requireempty` broken items match too, and the first match (Equipped, Picked) passes
  only when its condition is 0.
- None/Invalid: pass.
Matching = not excluded (identifier or tag), slot type if set, then identifier or tag listed,
or variant-of identifier listed (`allowvariants` default true).

Special case in condition evaluation (§5.2): with an **empty target list**, conditions pass
when every required-item rule has `matchonempty`.

### 4.11 Property objects of an item

An item's "property objects" are, in order: the item itself, then each component in creation
order (document order of component elements, nested components after their parent's
position in the creation sequence). Every item target expansion uses this list.

### 4.12 Required afflictions (OnDamaged)

Passes if there are no required afflictions. Otherwise the last attack result must have an
affliction list and at least one of its afflictions must match a requirement: same identifier
**or** same affliction type, and strength ≥ the requirement's `minstrength`.

---

## 5. Application pipeline

### 5.1 Single-target entry (character, limb, hull, use target, affliction callers)

1. Disabled → stop. Type mismatch → stop. Required items fail (§4.10) → stop.
2. Target invalid (§4.8) → stop.
3. Duration > 0 and not stackable: if a duration entry of this effect exists whose **first**
   target is this target: if `resetdurationwhenreapplied`, set its timer and duration to
   max(its timer, this duration) and its user to the effect's current user; stop either way.
4. Targets = the target's property objects if it is an item, else the target alone.
5. Conditions (§5.7) fail → stop.
6. Core apply (§5.3). Note: no interval gate before step 6; the gate happens inside §5.3.

### 5.2 List entry (item owners, nearby lists, containables, events, attacks)

1. Disabled → stop. Type mismatch → stop.
2. **Interval gate** (§5.5) keyed by the entity → waiting → stop.
3. Filter the given targets by validity (§4.8), keeping order.
4. If none remain: stop if the effect has target identifiers, or `onlyinside`, or
   `onlyoutside`; otherwise **continue with an empty list** (so OnBroken spawns/explosions
   still happen).
5. Required items (§4.10) or conditions (§5.7) fail → stop. **[client]** If it was the
   required items and `playsoundonrequireditemfailure` is set, play the sound (§12.1) first.
6. Duration > 0 and not stackable: if a duration entry of this effect has exactly the same
   target sequence: reset its timer to max(timer, duration) and its user — **regardless of
   `resetdurationwhenreapplied`** — and stop.
7. Core apply (§5.3).

### 5.3 Core apply (order of everything one application does)

Inputs: dt, entity, targets (list), optional world position.

1. Disabled → stop.
2. Lifetime: if `lifetime` > 0: lifetime timer −= dt; if ≤ 0 → stop (§5.6).
3. **Interval gate** (§5.5) → waiting → stop.
4. Plugin actions (DLC) run, in load order.
5. Compute the hull (character: its ragdoll's current hull; item: its current hull; else
   none) and the **position** (§5.4).
6. `<Use>` (§11.3).
7. `<DropItem>`, `<DropContainedItems>`, `<Remove>`, `<RemoveCharacter>`, sever/hide limbs
   (§11.4, §11.5), in that order.
8. If duration > 0: add a duration entry (§8) — the targets list is copied, the user is the
   effect's current user; **no property changes, afflictions, reductions or per-target
   actions happen now**.
   Else, for each target (list order) that has a property table:
   1. if it is an entity: skip it when removed; if it is an item and `randomcondition` ≠
      (0,0): condition = modified(condition, `Range(min, max)` unsynced, dt) (§6.4);
   2. if it is a limb: skip it when removed; **position = limb world position + offset**
      (no random part; this replaced position is used by everything after this step);
   3. each property effect in order (§6).
9. Explosions: each `<Explosion>` explodes at the position, damage source = entity,
   attacker = user (§11.1). Once per application, not per target.
10. Per-target actions (only when duration ≤ 0; skipped entirely for duration effects), for
    each target in order (null targets skipped):
    1. afflictions (§7.2);
    2. reductions (§7.4);
    3. AI triggers (§11.6);
    4. talent triggers (§11.6);
    5. trigger animations (§11.6);
    6. item targets: add tags, then remove tags (§11.7);
    7. force-say (§11.6);
    8. **authority only**: experience, skills, talent refund, talents, event targets
       (§11.6, §11.8). A target whose character has no info (or no talent tree for its job)
       with `<GiveTalentInfo>` present skips the rest of its authority actions.
11. Fire: if `<Fire>` size > 0 and there is an entity → a fire at the position in the hull
    (§11.2).
12. **Authority**: recipe unlocks (§11.9), then triggered events (§11.8).
13. **Authority**, with an entity and a spawner: character spawns, then item spawns (§10).
14. **[client]** presentation (§12): Steam timeline event, sound (always "play" here),
    particle emitters.
15. If `oneshot`: disabled = true.
16. If `interval` > 0 and there is an entity: interval timer[entity] = interval.

### 5.4 Position

1. Start: the given world position; else the entity's world position; else (no entity or
   removed entity) (0,0).
2. Only when no world position was given:
   - entity is a living (not removed) character and `targetlimbs` is set → the world position
     of the first listed limb type that exists and is not removed;
   - else if the effect targets Contained → the world position of the first item target;
   - else → the world position of the first target that is a non-removed limb, or the first
     target that is a character for which a `targetlimbs` limb exists (that limb's position).
3. Offset: `offset`; with `offsetcopiesentitytransform` and an item entity: × item scale,
   negate x if flipped horizontally, negate y if flipped vertically, then rotate by the
   item body's rotation (or minus the item's rotation if it has no body).
4. Add the offset, then `Vector(Range(0, randomoffset))` — **two unsynced draws, always**
   (also when `randomoffset` = 0): first the length, then the angle (`random.md` §3.3).

The position is computed once per core apply (plus the limb replacement of §5.3 step 8.2),
once per duration entry per tick (§8.2), and on enqueue / while waiting for delayed effects
(§9).

### 5.5 Intervals

State: a map from entity to remaining time, created lazily, one map per effect object.

**Gate(entity, dt)** returns "wait" or "go":
- no entity or `interval` ≤ 0 → go;
- if the map exists:
  - if it has the entity: remaining −= dt; if remaining > 0 → wait;
  - remove every entry whose entity is removed;
  - go;
- else (no map yet) if `randomizeinitialinterval`: create the map, remaining[entity] =
  `MT(entity id).NextDouble() × interval` (a fresh Mersenne Twister seeded with the entity's
  numeric id, one draw, `random.md` §2), and **wait**;
- else go.

After a successful core apply: remaining[entity] = interval (§5.3 step 16). The countdown is
f32 arithmetic with the f32 step: at 60 Hz an interval of 0.2 s fires every 13 attempts,
0.1 s every 7, 0.5 s every 30, 1 s every 61 (the remainder after the "expected" count is a
tiny positive number).

Consequences to reproduce:
- The gate is evaluated at **every** entry that calls it: item owners (§4.1 step 2), the list
  entry (§5.2 step 2), the limb owner (§4.5 step 1), and the core apply (§5.3 step 3). While
  waiting, the first gate decrements and stops, so the countdown is one dt per attempt. On
  the attempt that passes, later gates decrement again (remaining stays ≤ 0) — harmless,
  because a successful apply resets it.
- The gate in the list entry and item owner runs **before** validity, required items and
  conditions; when those then fail, remaining stays ≤ 0 and the next attempt passes at once.
  In the single-target entry the gate runs only in the core apply, i.e. after conditions.
- Several single-target applications per tick with the same entity (a character effect on
  AllLimbs, or This + Hull) each count down the same timer: the countdown is faster and,
  when it fires, only the application that reached 0 runs (one limb, not all).
- `randomizeinitialinterval` only acts while the map does not exist: only the **first**
  entity ever seen by this effect object gets a random start; later entities start with
  "go". For shared objects (afflictions, §1.2) that is the first character in the round.
- Removed entities are purged only when the gate runs for an entity (any) with an existing
  map and the effect is not waiting.

### 5.6 Lifetime and one-shot

- `lifetime` > 0: one timer per effect object, initialised to `lifetime` at load, decremented
  by dt in every core apply that is reached (before the interval gate). When ≤ 0 the effect
  never runs again (until the object is recreated). Not per entity.
- `oneshot`: after the first completed core apply the effect is disabled for the rest of the
  object's life (shared objects: for everyone).

### 5.7 Condition evaluation (`HasRequiredConditions`)

Given the target list (for duration/delay re-checks: the stored list):
1. No conditionals → pass.
2. Empty target list and required-item rules exist and all have `matchonempty` → pass.
3. Combine the conditionals in document order with the effect's operator (Or default) and
   short-circuit: Or returns pass at the first passing conditional; And returns fail at the
   first failing one; otherwise the result is "pass" for And and "fail" for Or.
4. Each conditional:
   - not `targetcontainer` → passes if **any** target passes it; when the conditional has a
     `targetitemcomponent`, only component targets whose **element name equals it exactly
     (case-sensitive)** are tested;
   - `targetcontainer` → find the first item or component in the target list and its item;
     if that item has no parent inventory → the conditional's result is "operator is
     NotEquals" (true only for `neq`/`!`… conditionals); otherwise owner = the inventory
     owner; with `targetgrandparent` and an item owner → owner = that item's inventory owner
     (may be none); an item owner: `HasTag` conditionals test the item only, others test
     any of its property objects (with the same component filter); a character owner →
     test the character; any other owner (none, a non-item non-character) → the conditional
     yields **no result and is skipped** (neither pass nor fail; with Or and no other passing
     conditional the effect fails, with And it is ignored).
5. How one conditional tests one target: `conditionals.md` §4.

---

## 6. Property access by name

### 6.1 Parsing a property effect value (load)

The attribute's string becomes:
- a **float** if it contains `.` and parses as an invariant float (sign, exponent, leading/
  trailing white space allowed; `3.402823466E+38` → float max);
- else an **int** if it parses as a 32-bit integer (sign and surrounding white space allowed,
  invariant digits);
- else **true/false** if, trimmed and lower-cased, it is `true` / `false`;
- else the **string** itself (e.g. `1e3`, `0,0,0,0`, `-10,-15`, `All`, `Team1`).

### 6.2 The property table of a target

Every target class exposes a table **name → property**, built once per runtime class:
**all public properties that have a getter** (instance and static, declared or inherited),
not only the ones marked serializable. Keys are case-insensitive. A name that is ambiguous
in the class (a property re-declared in a derived class with a different type) is left out.
Writing uses the property's setter even when that setter is **not public** (.NET 8 property
reflection looks the setter up including non-public ones); a property without any setter
(get-only) cannot be written (error, §6.4). An exception thrown by a setter arrives wrapped
and is caught and logged like any other error.

Abyssal consequence: for every target kind (item, each component kind, character, limb, hull,
structure, emitter properties) Abyssal needs a registry of **readable** and **writable**
properties by original name, with the original's type and setter semantics. The set used by
vanilla is listed in §16.9 / `conditionals.md` §11; mods may use any public property, so the
registry is grown by `cargo xtask mod-api-usage`, and an unknown name behaves as "not found"
(no change / conditional result per `conditionals.md` §4.2), never as an error.

### 6.3 Reading

- **float value**: float properties directly; int properties converted; any other type →
  error logged, 0.
- **bool value**: bool properties; other types → error, false.
- **generic value**: the property's value object (used for equality with strings,
  `conditionals.md` §4.3).
- A getter that throws → error logged and the neutral value above.

### 6.4 Writing (one property effect on one target)

Given the parsed value `v`, dt, and the effect flags:
- **modified(cur, x, dt)** = `x` if `setvalue`; else `cur + x × dt'` where `dt'` = 1 if
  `disabledeltatime`, else dt.
1. `v` is an int or float:
   - read the current value as float (§6.3);
   - n = modified(cur, v, dt);
   - float property → write n; int property → write **(int) n, truncated toward zero**
     (so small per-second additions to an int property never accumulate);
   - any other property type → fall through to step 4 with `v` itself (after the error from
     reading); e.g. an enum property with an int value is parsed from the number's text.
2. `v` is a bool → write it (non-bool property → error, nothing written).
3. (strings fall through)
4. Generic write of `v`:
   - enum property → parse `v`'s text case-insensitively as the enum (names or numbers); fail
     → error, nothing written;
   - `v` is a string → by property type: string as is; Point/Vector2/Vector3/Vector4/Color/
     Rectangle parsed with the XML parsers (`xml-reading.md`); Identifier; language
     identifier; localized string (raw); string array and identifier array split on `;`;
     any other type (float, int, bool, ushort…) → error, nothing written;
   - `v` not a string and of a different type than the property → error, nothing written;
   - same type → written.
5. A setter that throws → error logged, nothing else.

Errors are console errors (not fatal). Abyssal reports them through its normal channel and
must produce the same final state.

Every property write goes through the property's setter, so all setter side effects happen
(e.g. `Item.Condition` clamps, broadcasts, may fire OnBroken; `Door.IsOpen` toggles the door;
`Character.Oxygen` clamps to [−100, 100]; `Item.Tags` rebuilds tags). Those semantics belong
to the owning subsystem's spec.

### 6.5 Special names

- `Character.SpeedMultiplier` write → **stacks** instead of assigning: the character keeps
  the greatest value above 1 and the smallest value below 1 written since its last movement
  update; the effective multiplier is `max(0, greatest − (1 − smallest))`, recomputed and
  reset each movement update. Its getter returns the last computed multiplier. (The property
  itself has a private setter; writes go to the stacking routine.)
- `Character.HealthMultiplier` write → stacks the same way (greatest/smallest), computed
  `greatest − (1 − smallest)` and reset in the health update.
- Typical use is with `setvalue` (assign-like) and an OnWearing/Always type so the value is
  re-stacked every tick; an additive (non-`setvalue`) write stacks `current + v × dt`.
- `Item.Condition` writes on a multiplayer client are ignored by the setter (the server's
  condition is synced); single player and server change it. OnBroken therefore fires on
  clients when the synced condition reaches 0 (§3.2).
- `Item.Tags` (also via `settags`): replaces all non-prefab tags; prefab tags always stay.
- `Character.IsDead` has a public setter (setting true kills through the setter's logic).

### 6.6 `randomcondition`

Only in the immediate path (§5.3 step 8.1), for item targets: one unsynced `Range(min, max)`
draw per item target, written with modified(). With `setvalue` false the drawn value is
per-second (× dt). The duration path ignores it.

### 6.7 Component targeting and item-level properties

When the effect has a `targetitemcomponent` and a target is an **item**, a property effect is
**not** applied to the item if any component of the same item in the current target list has
a property with that name. (Valid targets include both the item and its matching component,
§4.8; this prevents e.g. `Color` being written to the item as well as to a `LineDrawer`.)
Only in the immediate path; the duration path writes to every target that has the property.

---

## 7. Afflictions and reductions

### 7.1 Multiplier (per affliction, per target character)

`m` = dt if neither `setvalue` nor `disabledeltatime`, else 1; then:
- entity is an item tagged `medical`: m ×= 1 + target's `MedicalItemEffectivenessMultiplier`
  stat; with a user: m ×= 1 + user's `MedicalItemApplyingMultiplier`;
- else entity is an item tagged `poison` (the poison affliction type tag) and there is a
  user: m ×= 1 + user's `PoisonMultiplier`;
- (afflictions only, not reductions) if the template is affected by attack multipliers:
  m ×= the effect's attack multiplier;
- `multiplyafflictionsbymaxvitality`: m ×= target max vitality / 100;
- with a user: buff template → m ×= 1 + user's `BuffItemApplyingMultiplier`; else if the
  template is `organdamage` and the target has an active affliction tag `poisoned` →
  m ×= 1 + user's `PoisonMultiplier`;
- template `dividebylimbcount`: m ×= 1 / (number of the target's limbs that are not removed,
  not severed and match `targetlimbs`), if that number > 0.
If m is nearly 1 (relative epsilon 1e-4, `conditionals.md` §4.4), the template itself is
used; otherwise a copy with strength × m (and the template's other settings).

Reductions use only the first two bullets (dt factor and the item-tag stats).

### 7.2 Immediate afflictions (duration ≤ 0)

For each target, each template in order:
- **character** target (skip if removed): multiply (§7.1); set the character's last damage
  source = entity; for each limb of the character in limb order that is valid
  (not removed, not severed, matching `targetlimbs`): deal the affliction to that limb at
  the effect position (no stun, no sound, zero impulse, attacker = template source = user,
  penetration = the template's penetration, stacking allowed unless `setvalue`, friendly
  fire per `ignorefriendlyfirerestrictions`; `character-health.md` §5), try severing by
  damage (§11.5) with damage multiplier 1 if `disabledeltatime` else 1/dt, register
  treatment results (§7.5); a **non-limb-specific** affliction stops after the first valid
  limb;
- **limb** target: valid unless removed, or severed (allowed for OnSevered effects), or not
  matching `targetlimbs`; multiply with the limb's character; deal to that limb as above.
- Other target kinds receive nothing.

The template's `probability` is applied by the damage routine (`character-health.md` §5).

### 7.3 Duration afflictions (per tick, §8.2)

Differences from §7.2:
- a character target receives the affliction through the character-level damage call at the
  character's world position (the health system picks the hit limb), not per limb; no
  severing; last damage source not set;
- a limb target: skipped if the limb or its character is removed (severed limbs **not**
  skipped); dealt at the limb's world position;
- attacker = the entry's user (the effect's user at the time the entry was made or reset);
  the multiplier's user-dependent stats use the effect object's **current** user;
- penetration is **not** passed (0);
- dt = the tick step.

### 7.4 Reductions (`<ReduceAffliction>`)

For each target and each (key, amount):
- character target, or a non-removed limb target (duration path: any limb target) whose
  character is not removed;
- treatment type = the effect's type if the entity is an item usable in the health interface,
  else none;
- reduce = amount × (§7.1 reduced multiplier);
- limb target → reduce matching afflictions on that limb; character → on all limbs (key
  matches identifier or type; semantics `character-health.md`); both paths (immediate and
  duration) pass the effect's **user** as the "attacker" of the reduction, which is what
  fires the user's `OnReduceAffliction` talents (only when some affliction matches and the
  per-affliction amount, total ÷ matching count, is positive; ability object: the target
  character and that amount, which the talent may change; vanilla `nobodyimportantdies`;
  `talents/03-abilities.md` §5); no user → no talent check;
- if the character is still alive: health change = vitality after − before; its AI is told it
  was healed by the user; with a user: medical skill adjustment by the health change (only if
  `cangivemedicalskill`); **[server]** karma update for the user (immediate path: only when
  `cangivemedicalskill`; duration path: always when there is a user).

### 7.5 Treatment registration (afflictions applied by medical items)

Only when the entity is an item usable in the health interface and a limb was hit: for every
affliction currently on the character that is also in the damage result (same prefab; for
limb-specific templates only if it sits on that limb): OnUse/OnSuccess effects stamp it as a
successful treatment now, OnFailure as a failed one; if `cangivemedicalskill`, the user's
medical skill is adjusted by the applied result. UI and skill hooks; belongs to
`character-health.md` §15.

---

## 8. Duration list

### 8.1 Entries

One global list (per process) of entries {effect, entity, targets (copy), duration, timer,
user}. Added at the end. Stacking rules on (re)application: §5.1 step 3 and §5.2 step 6. A
stackable effect (the default) adds a new entry on every application — an OnActive effect
with a duration applied every tick accumulates one entry per tick.

### 8.2 Processing (each tick, `TickSet::StatusEffects`, after the delay list)

From the **last** entry to the first:
1. `checkconditionalalways` and conditions fail on the stored targets (§5.7) → remove, next.
2. Drop removed targets (entities flagged removed; limbs whose character is missing or
   removed). No targets left → remove, next.
3. If every target is a character (or a limb of one) that is waiting to be spawned by a
   scripted event → skip this tick (timer does not run).
4. For each target in order:
   1. each property effect the target has → §6.4 with dt = the **coroutine delta time**
      (the frame's delta as seen by coroutines, `game-loop.md` §1.6); no `randomcondition`,
      no component filtering (§6.7);
   2. afflictions (§7.3) with the tick dt;
   3. reductions (§7.4) with the tick dt;
   4. trigger animations.
5. **[client]** presentation (§12) with the entry's entity and targets, at a freshly computed
   position (§5.4, with no world position); the sound only on the entry's first tick (timer
   still equal to its duration).
6. timer −= tick dt; if > 0 keep; else remove.

All timers are 32-bit floats decremented by the 32-bit step (1/60 rounded to f32), and the
entry acts on the tick that brings the timer to ≤ 0, so a D-second entry acts on one tick
more than D × 60 whenever the f32 subtraction leaves a tiny positive remainder: computed with
f32 arithmetic, 1 s → 61 ticks, 4 s → 241, 20 s → 1201, 0.25 s → 16, 0.3 s → 18. Reproduce
the f32 arithmetic, not a tick-count formula. Entries start in the same tick if it was applied before this stage
(characters) or in the next tick if applied later (items), per `game-loop.md` §3.6.

### 8.3 Clearing

At round end/start all delayed entries, all duration entries, the coroutines tagged for
status effects and **[client]** looping sounds are cleared.

---

## 9. Delayed effects

### 9.1 Enqueue: single-target entry

Differs from §5.1:
1. Type mismatch or required items fail → stop. (The disabled flag is **not** checked here.)
2. Not stackable: if a delayed entry of this effect exists whose first target is this target
   → stop.
3. Target invalid → stop.
4. Targets = **the target alone** (items are **not** expanded to their property objects).
5. Conditions fail → stop.
6. Timer type: add an entry {effect, entity, targets, delay, position, follow-targets flag}.
   Position = the given world position, or the computed position (§5.4); the follow flag is
   set when no world position was given.
No interval gate at enqueue in this path.

### 9.2 Enqueue: list entry

1. Type mismatch → stop. Disabled → stop.
2. Interval gate (§5.5) → wait → stop.
3. Required items fail → stop.
4. ReachCursor type and no controlled character → stop.
5. Not stackable: a delayed entry of this effect whose target sequence equals the **given
   (unfiltered)** list → stop.
6. Filter by validity (no "empty list" stop rule here: an empty list proceeds).
7. Conditions fail → stop.
8. Timer type: add {effect, entity, filtered targets, delay, the given world position (may be
   none), follow flag **off**}.

### 9.3 Processing (each tick, before the duration list)

From the last entry to the first:
1. `checkconditionalalways` and conditions fail on the stored targets → remove, next.
2. Timer type: delay −= tick dt; if still > 0: if the follow flag is set and the entity is
   not removed, recompute the stored position (§5.4) — **using the effect object's most
   recent scratch target list, not the entry's targets** (the list the last enqueue on this
   object filled) — and keep waiting. (Two unsynced draws per waiting tick.)
3. Otherwise run the core apply (§5.3) with the tick dt, the entity, the stored targets and
   the stored position (none → computed in §5.4), then remove the entry.

Consequences:
- The core apply re-checks disabled, lifetime and the interval gate, but **not** conditions
  (unless `checkconditionalalways` removed the entry), required items or validity.
- With `interval` > 0, entries that come due while the timer runs are silently dropped.
- A delayed effect with a duration adds a duration entry when it fires; the non-stackable
  duration check of §5.1/§5.2 is not repeated there, so repeated delayed firings can create
  several duration entries.
- A delayed effect whose entity has been removed still fires (position = last stored).

### 9.4 ReachCursor

Unsupported in 1.15.40.0 (warning at load). If used: only for projectile entities whose user
(or attacker, or launcher's owner) exists; "delay" = distance from the entity to that user's
cursor; it fires once the entity has moved at least that far from its start. Without a
projectile/user the enqueue is dropped (debug error). Vanilla: unused. Whether Abyssal
implements it or reports such effects as unsupported is a user decision (§19, D2).

---

## 10. Spawning (authority only, needs an entity)

### 10.1 Items

Entries in document order. With `spawnitemrandomly`: pick one entry (`GetRandomUnsynced`),
draw its count, then draw the probability; else for each entry: count first
(`Range(min, max + 1)` unsynced int; **throws** if `max + 1 < min` on the unsynced .NET
stream — an exception escapes the application, `random.md` §3.3), then `Range(0, 1)` <
probability. On success, spawn `count` times:
- **This / Target**: Target → once per entity target (position = that target's world
  position; source body = the target item's body if an item). Queue the prefab at
  position + `Vector(spread)` (unsynced). When spawned:
  - a rope component attaches to the source body's limb (if the source body belongs to a
    limb) **[server]** with a component event;
  - rotation: per `rotationtype` — None: `rotation`; This: `rotation`, minus π when the source
    body, else the item's body, faces left (only the flip counts, **not** the angle the body has);
    without any body from the item's rotation and horizontal flip. The source body is the limb that executes the
    effect (attacks and effects of a limb). A body that faces left always counts as its angle minus π;
    Target: angle from the spawn origin to the entity (origin = source body position (+ the
    user's submarine position if any), else the entity position); Limb: the source body's
    rotation; Collider: the item body's rotation, else the user's collider rotation + π/2;
    MainLimb: the user's main limb rotation; Random: `Range(0, 2π)` unsynced (projectiles: error,
    unchanged);
    then with a user: += `rotation` × user direction; then += `Range(−aimspread, aimspread)`
    (drawn before the switch, unsynced);
  - projectile → shot from the source entity's position itself (the `spread` scatter does not
    move it) by the user, ignoring the user's
    bodies unless it damages its user; a limb attack source applies the attacker's natural
    ranged attack multiplier; the projectile's submarine = the source's (`projectiles.md`);
  - else with a body: flipped direction if the parent item is flipped on exactly one axis,
    transform set to the rotation (minus π when flipped), impulse along the rotation ×
    `impulse`;
  - then "on spawned" (below).
  If the effect has no user and the entity is an item with a projectile component, the
  projectile's user becomes the effect's user first (§1.2).
- **ThisInventory**: character entity → its inventory; item entity → the first container of
  the item that can hold the prefab; none and not `spawnifcantbecontained` → nothing. Queue
  into the inventory (`spawnifinventoryfull`).
- **SameInventory**: the character's inventory or the item's parent inventory; none →
  spawn at the position only with `spawnifnotininventory`.
- **ContainedInventory**: the entity's inventory (character) or its first container (item;
  with `spawnifcantbecontained` false and the prefab not containable → nothing); spawn into
  the first contained item's inventory that can probably take it (or any, with
  `spawnifinventoryfull`).
- **On spawned**: with a user, every effect of every component of the new item gets that user;
  `equip` → try to equip in a character inventory (no limb replacement); condition =
  parent condition × `condition` with `inheritcondition` and an item entity, else max
  condition × `condition`; `inheriteventtags` → active scripted events copy the entity's tags.

### 10.2 Characters

With `spawncharacterrandomly`: one entry (`GetRandomUnsynced`); else all, in order. Per entry:
- inherited team (if `inheritteam`): character entity → its team; item → the team of its root
  inventory character, else its previous inventory's owner, else its submarine's team (an
  outpost sub of team FriendlyNPC gives Team1 outside PvP); other map entities → submarine
  team; fallback Team1 (PvP: None);
- queue `count` spawns at position + `Vector(spread)` (unsynced) + `offset`.
- On each spawn: force-friendly group; team change (immediate); if `totalmaxcount` > 0 and
  the number of characters of that species and team now exceeds it → queue its removal and
  stop; pet owner = the previous inventory owner of an item entity; when all `count` have
  spawned → form a swarm; affliction on spawn (main limb; unknown id → message, stop);
  stun; for each **character** target: inventory transfer slot by slot (warning when the
  capacities differ), buffs/afflictions transfer (strength scaled by new max vitality / 100,
  to the limb of the same type, else main limb); then — because the loop counter captured by
  the callback already equals `count` when the queue runs — **for every spawned character**:
  transfer control (client: the controlled character; server: the owning client) and, if
  `removepreviouscharacter`, queue the target's removal; `inheriteventtags`.
  (Settled from the language rules: the callback captures the loop's single counter
  variable, and the spawn queue runs later in the spawner's update, `game-loop.md` §3.7; the
  inner inventory loop declares its own counter, which shadows the outer one only inside that
  loop.)

---

## 11. Other actions

### 11.1 Explosion

`<Explosion>` children are explosion definitions (`attacks-and-explosions.md`); exploded at
the §5.3 position each application, damage source = entity, attacker = the effect's user.
Projectiles set a damage multiplier on the explosions of their OnImpact effects at launch.

### 11.2 Fire

`fire.md` §3.2: a fire source at the position in the computed hull with the user as source
character; width set to the size.

### 11.3 Use

For each item target (`<Use>` count times): skip removed items; user = the owner character of
the item's parent inventory if `getuserfromparentinventory`, else none; the use-target
character = the first non-removed character target, or the character of the first limb
target (that limb is the use-target limb). Without component attributes → use the whole item
with the core dt (not 1, even with `disabledeltatime`; `handheld-weapons.md`). With
`dependeditemcomponent`: proceed only if the first component with that name was used in its
last update; with `itemcomponent`: use every component with that name.

### 11.4 Remove, drop

- Drop item: each item target is dropped (no dropper).
- Drop contained: item targets → every item in each of their containers; character targets →
  every item in the inventory; dropped with no dropper.
- Remove: each item target queued for removal.
- Remove character: for each character target (or limb's character): with
  `moveitemstocontainer`, queue spawning the container prefab (first prefab with that tag,
  else that identifier; none → error) at the character's position; when it spawns, tag it
  `name:<character name>` and `job:<job name>` and move the inventory into it (dropping what
  does not fit); queue the character's removal.

### 11.5 Severing and hiding limbs

Only with `<SeverLimb>`/`<BreakLimb>` or `<HideLimb>`. For each target, counting severed
limbs:
- target limb, or (character target with `targetlimbs`) the first existing limb of a listed
  type (severed limbs included);
- a character target without `targetlimbs` and with sever: every limb in an **unsynced random
  order** (`Randomize`), skipping removed, severed or hidden limbs, tries to sever with the
  sever probability, not caused by damage, attacker = user, beheading per `allowbeheading`;
  stop when `count` (≥ 0) severings succeeded;
- a limb: sever (as above) and stop the whole loop when the count is reached; hide → hide and
  disable the limb for the hide duration.
Severing mechanics: `ragdoll.md` §9.5. Severing **by damage** after affliction hits (§7.2)
uses the same probability with the hit's result.

### 11.6 Character-related one-shots

- **AI trigger** (any player-uncontrolled target character, or the limb's character, or the
  entity character): only for enemy AI; for each trigger in order: skip if `Value()`
  (unsynced) > probability; when the target is a limb of another character and the last
  damage hit a different limb, skip; skip if last damage < `mindamage`; launch and stop.
- **Talent trigger**: the target character checks talents of kind "on status effect
  identifier" with each identifier.
- **Trigger animation**: target character (or the entity character): load the temporary
  animation; failures are remembered per (character, animation) and not retried; errors
  are only reported when the species is in `expectedspecies`.
- **Force say**: the target (if it can speak) says the text with that identifier (fallback:
  the identifier itself), optionally in radio, optionally ignoring speech impediments.
- **Authority only**: experience (each `<GiveExperience>` to the character's info);
  skills (`randomskill` = a random skill of the job, unsynced; amount × dt if
  `usedeltatime`; proportional → skill gain rule, else plain increase; talents triggered
  unless disabled); talent refund +1 point; talents (random viable one, unsynced, or each
  listed one not yet unlocked and not in the job's talent tree).

### 11.7 Item tags

Item targets: add every `<AddTag>` tag, then remove every `<RemoveTag>` tag (prefab tags
cannot be removed; item spec).

### 11.8 Events

- `<TriggerEvent>`: authority, with a game session event manager: each prefab instantiates an
  event with the manager's seed and is queued; scripted events get tags: targets that are
  entities (target tag), the entity (entity tag), the user (user tag) — empty tags skip.
- `<EventTarget>`: authority: the first active event with that identifier gets all entity
  targets under the tag.

### 11.9 Recipes

Authority with a session: each recipe identifier is unlocked for the team of the user, else of
the first character found among the targets, else Team1, with notifications.

---

## 12. Client presentation hooks **[client]**

### 12.1 Sounds

`<Sound>` children (loaded with the round-sound loader; missing files are dropped). Selection
mode attribute `selectionmode` (Random default; All; ItemSpecific = item id mod count;
CharacterSpecific = character id mod count); `loop` from the last sound child. Play rules: if
the entity's submarine is loading → nothing; if no channel is playing or `forceplaysounds`:
fade out the old channel, then play (All → every sound; else one, random choice with
`Rand.Int` unsynced); otherwise only move the playing channel. A looping sound is kept alive
while the effect keeps being applied (re-applied within 0.1 s or a duration entry of the
effect exists), follows the emitter, eases gain towards the volume property (±0.1 per update),
re-checks muffling every 0.2 s, and is stopped beyond 1.1 × its far range. Audio spec owns the
details.

### 12.2 Particle emitters

Every `<ParticleEmitter>` child emits with dt at the position in the hull. Emission angle:
for prefabs that copy the entity or target angle: from the item body (rotation, plus π when
facing left; mirrored with `copyentitydir`), or from the item's rotation; or from the target
limb (first `targetlimbs` limb of a character entity, else the first limb target / character's
first target limb) including the limb sprite orientation. Entities on a moving submarine layer
pass the layer velocity. `particles.md` owns emission.

### 12.3 Particle emitter targets

§4.1 step 10: such effects only change emitter properties on clients.

### 12.4 Steam timeline

Adds a timeline event with title, description, icon, priority 1 and the entity's submarine.
Whether Abyssal reproduces it (through the Steamworks layer) or ignores it is a user decision
(§19, D3).

---

## 13. Randomness

| Draw | Stream | When |
|---|---|---|
| random offset length + angle | unsynced | every core apply, every duration entry tick, every delayed enqueue without position and every waiting tick of following delayed entries (§5.4) |
| initial interval | `MT(entity id)` (fresh) | §5.5 |
| `randomcondition` | unsynced | per item target, immediate path |
| spawn entry pick, count, probability, spread, aim spread, random rotation | unsynced | §10 |
| limb order for severing | unsynced (`Randomize`) | §11.5 |
| AI trigger probability | unsynced | per trigger tried |
| random skill, random talent | unsynced | authority |
| sound pick | unsynced | client |

Only the initial interval must match across machines (it decides when a periodic effect
first runs on server and clients). All other draws are unsynced in the original; Abyssal may
use its own unsynced stream but must keep the **number** of logical draws irrelevant to synced
state (it is).

---

## 14. Networking

### 14.1 Apply-status-effect item event (server → clients)

Sent by the server for effects whose result must run on clients (projectile hits, melee hits,
treatments, repair results, connection panel failures, throwables, items broken by fire/OnFire,
impacts). Payload, in order:
1. action type: ranged integer 0..32 (6 bits; the range is the enum's name count − 1, §3.1);
2. component index (byte; 255 = whole item);
3. target character id (u16; 0 = none; a removed character is sent as none);
4. target limb index in the character's limb array (byte; 255 = none, also when no character);
5. use target id (u16; 0 = none);
6. has position (bool), then x, y (f32) when set.

Client: an out-of-range component index → whole item. Whole item → the item applies all its
effects of the type with delta time 1, as a network event (condition check bypassed). One
component → that component applies its list with delta time 1, **no user**. The wire format
itself belongs to the networking spec; byte-parity tests there.

### 14.2 What clients compute themselves

Shared-code applications (Always, OnActive, OnWearing, character and limb types, duration and
delay lists) run on clients too. Client results are overwritten by synced state where the
state is synced (item condition is never changed locally; character health and oxygen,
positions, door states come from the server). Spawns, removals of characters, experience,
skills, talents, recipes and events are authority-only and replicated by their own messages.
Severing on clients follows the server's character status messages.

### 14.3 Scripted events

`StatusEffectAction` writes its targets to clients on the server (events spec).

---

## 15. Edge cases and quirks to reproduce

1. **No target type**: an effect without `target` has no flags. Character, limb and
   affliction owners never call it (every call there is behind a flag). Item owners (§4.1)
   add no targets but, without target identifiers, still run the core apply with an **empty
   target list** (§5.2 step 4): explosions, fire, spawns, sounds and particles happen at the
   item; property effects, afflictions and per-target actions do nothing. Callers that pass an
   explicit list (events, repair tool) still filter it by validity only. Vanilla has 11 such
   effects, all on item components: e.g. the clown item's Holdable, traitor projectiles and
   melee weapons, the coilgun loader's `condition="-10"` (changes nothing: no target) and
   `<SpawnItem>` (spawns), the explosive throwable's OnImpact/OnFire/OnBroken (the OnBroken
   explosion happens at the item).
2. **Identifiers + This on items** (§4.1 step 8): never runs.
3. **Linked targets don't count** as "has targets" for items with identifiers.
4. **Empty target list still applies** (§5.2 step 4): explosions, spawns, sounds of e.g.
   OnBroken effects whose item is no longer a valid target.
5. **Limb targets move the position** of later explosions/fires/spawns (§5.3 step 8.2).
6. **Duration effects skip all per-target one-shots** (AI/talent triggers, tags, force-say,
   experience, skills, talents, event targets).
7. **Non-stackable list re-application resets** the timer even with
   `resetdurationwhenreapplied="false"` (only the single-target entry honours it). Vanilla's
   only `resetdurationwhenreapplied="false"` (Watcher OnDamaged) is a character effect
   targeting This → single-target path → honoured.
8. **Delayed single-target entries** store the item itself, not its components; conditions on
   such entries see only the item.
9. **Shared affliction effect objects**: one-shot, lifetime, user and initial-interval
   randomisation are global per affliction prefab.
10. **Typos become no-op property effects** (`checkconditionalways`); unknown conditional
    attributes become conditionals that fail (`conditionals.md` §4.2).
11. **Int properties truncate** additive per-second changes.
12. **Interval timers keyed by entity** are shared by every application path of the effect
    object with that entity (e.g. a containable rule's effect applied to several contained
    items shares the container's timer).
13. **Character spawn control transfer** runs for every spawned character (§10.2).
14. **Count range error throws** (`mincount` > `maxcount` + 1).
15. **Looping sound update aborts** the remaining looping-sound updates of that frame when one
    sound is stopped for distance (client; the stopped set is purged next frame).

---

## 16. Worked examples (vanilla)

### 16.1 Welding tool (`Items/Tools/tools.xml`, `RepairTool`)

- `OnUse` `targettype="Contained" targets="weldingfueltank" Condition="-1.0"`: while firing
  (OnUse each tick with dt = 1/60), the contained welding fuel tank loses 1 condition per
  second: 1/60 per tick. Targets: §4.1 Contained with the identifier filter → tank +
  components; property `Condition` exists only on the item.
- `OnSuccess` `targettype="UseTarget" targets="weldable" Stuck="5.0"`: per tick of a
  successful hit on a weldable door, the door component's `Stuck` += 5 × dt (`doors.md`).
  The repair tool's own target set (§4.7) = the door item + its components; all are valid
  (the item has the `weldable` tag, which also validates its components); `Stuck` exists only
  on `Door`.
- `OnSuccess` `UseTarget targets="item" Condition="-3.0"` with `<Conditional HasTag="neq
  weldable"/>`: other items lose 3 condition per second while welded.
- `OnSuccess` `targettype="Limb"` with `burn` 2.5: per tick 2.5 × dt burn to the hit limb
  (§7.2, limb target).
- `OnUse Contained targets="oxygentank" delay="1.0" stackable="false" Condition="0"
  setvalue="true"` + explosion: one second after starting to weld with an oxygen tank inside,
  the tank's condition is set to 0 and an explosion (range 150) happens at the tool; while
  one is pending, further OnUse ticks do not queue another (§9.2 step 5).

### 16.2 Morphine (`Items/Medical/medical.xml`, `antidama1`, `MeleeWeapon`)

- `OnSuccess UseTarget duration="20"` with `ReduceAffliction type="damage" amount="2.0"`,
  `burn 0.1`, `Affliction oxygenlow 1.0`, `opiateaddiction 1.0`, `opiateoverdose 1.0`, …:
  one injection creates one 20 s duration entry (stackable). Per tick: damage-type
  afflictions reduced by 2 × dt × (1 + target's medical effectiveness) × (1 + user's applying
  multiplier) — morphine is tagged `medical` — over 1201 ticks (§8.2), ≈ 40.03 in total at
  stat 0;
  `oxygenlow` +1 per second through the character-level damage call (§7.3).
- `OnSuccess This Condition="-100" setvalue="true"`: the syringe's condition is set to −100,
  clamped to 0 → OnBroken → `<Remove/>`. The duration entry keeps its (now removed) entity;
  it still reads the item's tags for the multiplier (§7.1).
- `OnImpact UseTarget multiplyafflictionsbymaxvitality="true" AllowWhenBroken="true"` with
  `stun 0.1`: OnImpact runs with delta time 1 (§3.2), so a thrown syringe applies stun
  0.1 × max vitality / 100 (before the health system's own scaling).

### 16.3 Oxygen tank (`Items/Tools/tools.xml`, `oxygentank`)

- `OnFire This Condition="-10.0" statuseffecttags="onfire" duration="1" stackable="false"`:
  each tick in a fire (dt) the list entry finds the existing entry (same target sequence) and
  resets it to 1 s; the entry drains 10 condition per second (coroutine dt).
- `OnBroken This delay="1" stackable="false"` + `<Conditional HasStatusTag="onfire"/>` +
  explosion: when the tank breaks while the "onfire" entry exists (its targets contain the
  tank), a delayed explosion is queued; it fires one second later (§9). Breaking without fire
  → no explosion.

### 16.4 Diving suit (`Items/Diving/divinggear.xml`)

- `<Containable items="oxygensource">` rule effects, entity = the suit:
  `OnWearing target="Character" OxygenAvailable="1000.0"`: while worn, the wearer's
  `OxygenAvailable` += 1000 × dt per tick (what the character does with that value per update
  belongs to `character-health.md`).
  `OnWearing target="Contained" Condition="-0.3" comparison="And"` with three
  `TargetContainer="true" TargetGrandparent="true"` conditionals: the tank (target) → its
  container is the suit → grandparent = the wearer (character) → the wearer must be alive,
  have `DecreasedOxygenConsumption` < 99 and need air; then the tank loses 0.3 condition/s.
- `OnWearing target="Character" ObstructVisionAmount="0.5" PressureProtection="4000.0"
  LowPassMultiplier="0.2" setvalue="true" disabledeltatime="true"`: assigned every tick.
- `<Containable items="oxygenitetank">` with `SpeedMultiplier="1.2" setvalue="true"
  targetslot="0"`: stacks a 1.2 speed multiplier (§6.5). (`targetslot` on a containable rule's
  effect is read but unused in that path.)

### 16.5 Detonator (`Items/Weapons/explosives.xml`, `LightComponent`)

- `OnActive This interval="0.2" disabledeltatime="true" charge="-0.2" stackable="false"`:
  every 0.2 s — **13** ticks at 60 Hz, because the f32 countdown 0.2 − 12 × (1/60) leaves a
  tiny positive remainder (§5.5) the `PowerContainer.Charge` drops by 0.2 (per application),
  i.e. the charge counts down in seconds; the beep sound plays each time (`forcePlaySounds`).
- `OnActive This IsOn="false"` + `<Conditional attached="false"
  targetitemcomponentname="Holdable"/>` (Or): `targetitemcomponentname` is not a recognised
  setting, so it becomes a second conditional on a non-existent property (always fails);
  with Or the first decides: when detached, the light turns off.
- `OnActive target="Contained"` with `<Use/>` and `<Conditional targetcontainer="true"
  targetitemcomponent="PowerContainer" charge="0.0"/>`: when the detonator's charge reaches
  (nearly) 0, the contained explosive is used (detonates).
- Connection `activate` input: `OnUse This IsOn="true" charge="3.402823466E+38"
  setvalue="true"` with `<Conditional IsOn="false"/>`.

### 16.6 Reactor (`Items/Reactor/reactor.xml`)

- `InWater This condition="-0.5"` + `<Conditional condition="gt 10"/>`: submerged reactors
  lose 0.5 condition per second down to 10.
- `OnBroken This FissionRate="0.0" disabledeltatime="true"` + `<Conditional AvailableFuel="gt
  1"/>` + explosion (750): meltdown explosion only with fuel. Since the item is broken
  (condition 0) the effect still runs because its type is OnBroken.
- `OnBroken Contained Condition="0.0" setvalue="true"`: fuel rods destroyed.

### 16.7 Frag grenade / Molotov

Grenade fuse and explosion timing: `handheld-weapons.md` §5.5. Molotov: `<Fire size="400">`
(`fire.md` §3.2).

### 16.8 Afflictions

`Afflictions.xml` vomiting: `target="Character" targetlimbs="Head" delay="0.3" duration="1"`
with a particle emitter: a delayed single-target entry (character) that adds a 1 s duration
entry when it fires; position = the head limb (§5.4, character entity with `targetlimbs`).

### 16.9 Vanilla property-effect names (owner: type)

`condition` (Item: float), `ison` (LightComponent/Pump/RelayComponent: bool),
`speedmultiplier` (Character: stacked float), `oxygenavailable` (Character: float),
`showmessage` (Terminal: string), `voltage` (Powered: float), `ignoresignals` (ItemComponent:
bool), `snapped` (Rope: bool), `usehulloxygen` (Character: bool), `isactive` (ItemComponent:
bool), `charge` (PowerContainer: float), `hideface` (Character: bool), `reload`
(RangedWeapon/MeleeWeapon/Turret/ElectricalDischarger: float), `indestructible` (Item: bool),
`closingspeed` (Door: float), `holdpos`, `handle1` (Holdable: Vector2), `holdangle`
(Holdable: float), `oxygen` (Character: float, clamped −100..100; Hull: float),
`pressureprotection` (Character), `availablefuel` (Reactor), `lowpassmultiplier`,
`obstructvisionamount` (Character), `scale` (Item/Limb), `isopen` (Door: bool),
`healthmultiplier` (Character: stacked), `soundrange`, `sightrange` (Item), `alpha` (Limb),
`noninteractable`, `isdangerous`, `descriptiontag`, `dontcleanup`,
`spawnedincurrentoutpost`, `allowstealing` (Item), `cameraaimoffset` (Holdable),
`spritecolor` (Item: Color), `obstructvision` (Character), `spritedepth` (map entity),
`isdead` (Character), `stuck` (Door), `fissionrate` (Reactor), `tags` (Item: string),
`indetectable` (any entity), `invisibletimer`, `disablefocusingonentities`,
`ignoremeleeweapons`, `camerashake`, `aiturretpriority`, `maxperceptiondistance`, `noise`,
`doesbleed`, `disablecreaturesaving`, `unkillable`, `usehealthwindow`, `enabledespawn`,
`collapseeffectstrength`, `lockhands`, `disablerunning` (Character), `disablecontrols`,
`autopilot`, `maintainpos`, `useautodocking` (Steering),
`canbepicked` (ItemComponent), `blinkfrequency` (LightComponent), `writtenname` (NameTag),
`usablein` (Controller/Propulsion/RepairTool), `text` (ItemLabel), `maxflow`, `disabled`
(Pump), `skillrequirementmultiplier` (Fabricator/Repairable), `fabricationspeed`
(Fabricator), `keepopenwhenequipped`, `locked` (ItemContainer, also ConnectionPanel),
`state`, `allowselectingwhenselectedbybot` (Controller), `shouldbeopen`, `isjammed` (Door),
`extraload`, `fireprobability` (PowerTransfer; also RepairTool with `firedamage`), `jamtimer`
(WifiComponent), `zoom` (Sonar), `triggerinfographic` (Reactor), `autotemp` (Reactor).
Two vanilla names exist on **no** target class and are no-ops: `soundselectionmode` (sounds
read `selectionmode` from the `<Sound>` child) and `multiplybymaxvitality` written on the
effect element (it belongs on `<Affliction>`), besides the typo `checkconditionalways`.

---

## 17. Abyssal design notes (non-normative)

`docs/ARCHITECTURE.md` §8.1: effects are compiled at load. Suggested compiled form, keeping
the behaviour above:
- per effect: flags, target set, filters, the ordered property-effect list with the parsed
  value; property names resolved lazily **per target kind** to a registry slot (or "absent")
  and cached — never resolved once globally, because the same name means different properties
  on different targets;
- per-object runtime state (§1.2) in a component keyed by the owner, with affliction-prefab
  effects in a global resource (shared state is behaviour);
- duration and delay lists as ordered `Vec`s processed from the back, exactly as §8–§9;
- conditionals compiled per `conditionals.md` §10.

---

## 18. Test plan

Unit tests (hand-written fixtures; mock entities with property tables):

1. Classification (§2.4): an element with `Condition`, `setvalue`, `range` (with and without
   Nearby), `tags` (with/without duration, with setvalue), `settags`, `stackable`,
   `checkconditionalways` → expected property-effect list and settings.
2. Value parsing (§6.1): `-0.5`→float, `5`→int, `" 7 "`→int, `1e3`→string,
   `3.402823466E+38`→float max, `True`→bool, `-10,-15`→string.
3. Writes (§6.4): additive float with dt 1/60; setvalue; disabledeltatime; int property with
   +1/s never changing; bool; Vector2 from string; enum from int; string into float → error,
   unchanged.
4. SpeedMultiplier stacking (§6.5): writes 1.2 and 0.5 in one tick → effective 0.7.
5. Item target building (§4.1): Contained with identifiers and slot; This with identifiers →
   no run; Character on OnContained in a character inventory → owner; Linked not counting.
6. Validity (§4.8): `monster`, `item`, `itemcomponent`, component by instance identifier vs
   element name.
7. Nearby (§4.9): boundary `dx = r` excluded by the strict circle test; powered fast path no
   duplicates.
8. Pipeline order (§5.3): recorder targets prove the order of use, remove, properties,
   explosion, afflictions, reductions, fire, spawns; limb target moves the position.
9. Non-stackable duration: list path resets despite `resetdurationwhenreapplied=false`;
   single path honours it.
10. Duration processing (§8.2): back-to-front, removed targets dropped, timer counts ticks
    (f32: 20 s → 1201 ticks, 1 s → 61 at 60 Hz), checkconditionalalways removal.
11. Delays (§9): single path stores the item only; follow-position uses the scratch list;
    interval drops due entries; disabled not checked at single enqueue.
12. Intervals (§5.5): 0.2 s at 60 Hz fires every 13 attempts (f32), 0.5 s every 30, 1 s
    every 61; randomize initial with MT(id)
    for the first entity only; AllLimbs with interval fires on one limb.
13. Lifetime and one-shot on a shared (affliction) object affect all characters.
14. Afflictions (§7): multiplier composition; non-limb-specific stops after the first limb;
    duration path uses the character-level call; reductions with medical tag stats.
15. Spawns (§10): count/probability draw order with a scripted unsynced stream; `mincount`
    > `maxcount` + 1 → error reported, never a panic; the rest per decision D1 (§19).
16. Network event (§14.1): encode/decode round trip; 6-bit type field.

Parity (need the install, `#[ignore]`):

17. Load every vanilla `<StatusEffect>`; compare counts of §2/§3/§4 survey tables and the
    property-effect lists.
18. Probe (needs a .NET runtime and the original assemblies): for a list of scripted
    scenarios (welding a door for 2 s, morphine injection, oxygen tank in fire, diving suit
    worn for 10 s, detonator countdown), dump per-tick property values and compare with
    Abyssal's simulation.

---

## 19. Settled questions, UNVERIFIED points and decisions for the user

Settled from the sources (kept here so nobody re-opens them):
- **Enum value count on the wire** (§3.1, §14.1): the .NET 8 runtime builds the enum value
  list from **every** static field of the enum, aliases included (native
  `Enum_GetValuesAndNames` walks all field definitions; the managed side only sorts), so
  `ActionType` has 33 values and the field is a ranged integer over 0..32 = 6 bits.
- **Non-public setters** (§6.2): .NET 8 `PropertyInfo.SetValue` resolves the setter with
  non-public accessors included; private setters are written.
- **Character spawn control transfer** (§10.2): C# closure and spawn-queue rules.
- **Effects without targets** (§15.1): all 11 vanilla cases are item-component effects.
- **Vanilla property names** (§16.9): all resolved to owner classes, two no-ops identified.

UNVERIFIED (needs the running game): none. The behaviour is fully determined by the
reference source; the parity probes of §18 test 18 confirm the implementation, not open
points.

### Decisions for the user

- **D1. Broken spawn counts** (§10.1, §15.14): with `mincount` > `maxcount` + 1 the original
  throws out of the whole application (the rest of that application is lost). Options: (a)
  reproduce the abort exactly (report an error and stop the application at that point); (b)
  report and skip only that spawn entry. Behaviour differs only for broken content; (a) keeps
  parity. **Decided by the user (2026-12-20): (a)**, plus a warning at content load.
- **D2. `delaytype="ReachCursor"`** (§9.4): unsupported by the original (load warning),
  unused in vanilla. Options: (a) implement as described; (b) report such effects as
  unsupported and treat them as Timer. **Decided by the user (2026-12-20): (b)** — like the
  original, with a log line.
- **D3. `<SteamTimelineEvent>`** (§12.4): client-only Steam timeline markers. Options: (a)
  forward to Steamworks (covered by the Steamworks licence exception); (b) ignore (ledger
  `wontfix`). **Decided by the user (2026-12-20): (b) for now**; forward to Steamworks once
  the Steam layer exists.

## Implementation status (Abyssal)

Audit fix (2026-12-20): "item in water" (§3.2) uses the hull's simulated (eased) surface
and requires water > 0; a waterproof container chain keeps the item dry
(`EffectLibrary::waterproof`), and such an item without NotInWater effects runs neither
InWater nor NotInWater. Test: `tests/machine_damage.rs`
`item_in_water_uses_the_eased_surface_and_waterproof_containers`.

Content side: `crates/abyssal-content/src/status_effects/` — `action.rs` (§3.1 action types
with the `OnDeath` alias and the 33-name network range, §4.0 target flags), `value.rs` (§6.1
value typing, `NearlyEqual`), `effect.rs` (§2.2–§2.11: every attribute and child, the §2.4
classification with the public-field list, afflictions/reductions resolved through an
`EffectLoadContext`, required items, spawns, D1 load warning, D2 warning, D3 ignored),
`item.rs` (§2.1 per-component lists with `inheritstatuseffectsfrom` and the merged lists,
connection-panel effects, §2.12 overrides, `<IsActive>` lists), `conditional.rs`
(`conditionals.md`, plus the §5.7 effect combination). `<Containable>` rules keep their
loaded effects (`ContainableDef::effect_defs`); `ItemPrefab` keeps `fireproof` and its root
attributes. Ignored install test `crates/abyssal-content/tests/status_effects_install.rs`:
all 3 640 `<StatusEffect>` elements of `Content/` and `DLC/` (2 908 in `Content/`, the §1
survey figure) and 2 127 conditional elements load; the only error is the one the original
reports too (`coilgun.xml` line 587, a `<RequiredItem>` without `type`, §4.10); 11 effects
without targets in `Content/` (§15.1) plus 7 in the DLC are "safe errors".

Simulation side: `crates/abyssal-sim/src/sim/effects/` — `mod.rs` (state keys and
`EffectStates` §1.2, `EffectLists` §8–§9, `EffectHooks`, `EffectLibrary`, build, systems,
connection effects), `target.rs` (targets, positions, hulls, property objects §4.11, nearby
search §4.9), `props.rs` (§6.2–§6.5 property registry), `env.rs` (conditionals over the
ECS world), `apply.rs` (§4.1–§4.2 item owners, §4.8 validity, §4.10 required items, §5.1–§5.7
entries and core apply, §5.5 intervals with f32 counting and `MT(id)` initial draws, §5.6,
§6.4 writes, §6.6, §6.7, §7.1–§7.4 afflictions and reductions through the health container,
§9.1–§9.2 enqueue, §10 draws with D1 abort, §11.2 fire, §11.7 tags), `lists.rs` (§8.2,
§9.3), `triggers.rs` (call sites). Tests: unit tests in `effects/tests.rs` (interval counts
13/30/61, randomised first interval, `modified`, speed stack, f32 duration counts),
`crates/abyssal-sim/tests/status_effects.rs` (OnActive, interval in the item loop,
Contained with identifiers and This-with-identifiers, §16.3 burning tank with the delayed
explosion and `HasStatusTag`, OnBroken once on the crossing, InWater/NotInWater, D1 abort
keeps the one-shot armed, tags, bag properties, hull oxygen, And conditionals, stacked
character speed multipliers) and the ignored install tests
`crates/abyssal-sim/tests/status_effects_install.rs` (all 301 install subs for 300 ticks:
conditions and hull values finite and in range; Humpback with six vanilla species and
afflictions for 600 ticks). The reactor's `AvailableFuel` special case is replaced by the
containable rules' own OnContaining effects (the fallback stays for worlds without
inventories); the reactor tests are unchanged and pass.

Trigger points wired (§3.2): items — Always and OnContained/OnNotContained before the
components, each component's OnActive right after its update (powered: the device's
`on_active`; pumps and vents: their flags; signal components: their active flag; containers
when updating; unmodelled components: their `isactive` property), OnWearing from a worn
wearable's position, InWater/NotInWater after the components, OnBroken on the crossing,
OnSpawn at map load, OnFire from the fire areas (`TickSet::Structures`), OnPicked from
inventory events, connection effects (`signals.md` §5.2 step 6, §7 step 3) as OnUse;
containers — OnActive, OnContaining, OnWearing, OnInserted, OnRemoved at the container's
position in the item loop; characters — OnSpawn, Always (also dead), InWater/NotInWater,
OnActive, OnDeath (from the health events) with the affliction cascade (delta time 1);
afflictions — active effects (OnActive with dt) and periodic effects (delta time 1)
requested by the health update. Public entry points for systems that come later:
`effects::apply_item_effects`, `apply_component_effects` (§4.2 with user, attack
multiplier, character, limb, use target), `apply_effect_list`, `apply_effect_single`.

Carried out since 2026-12-22 (`effects/actions.rs`, `effects/limbs.rs`, `sim/spawner.rs`): character
spawns (§10.2), drop, drop contained, remove character, hiding limbs, AI triggers, force-say,
triggered events and event targets, auto-injection (`item-containers.md` §7.2) and `setactive`.
Limb effects (§4.5) and the characters' OnDamaged (with `requiredafflictions` and
`onlyplayertriggered`) and limbs' OnSevered run too. Properties read by their systems:
`InDetectable` (`ai-core.md` §4.5), `AITurretPriority`, `IsDangerous`, `CameraShake`,
`InvisibleTimer`, the steering's `DisableControls`.

Reported as hooks (`EffectHooks`, one tick, in order; `HookKind`): explosions (§11.1),
`<Use>` (§11.3), drop / drop contained / remove items / remove characters (§11.4),
severing and hiding limbs (§11.5), AI triggers, talent triggers, trigger animations,
force-say, authority actions (experience, skills, talent refunds, talents, event targets,
§11.6, §11.8), recipe unlocks (§11.9), triggered events (§11.8), item spawns with the drawn
count and character spawns (§10), client presentation (sounds and particle emitters, §12).

Not wired yet (need systems that do not exist): OnUse/OnSecondaryUse from item use (the
interaction work reports these as trigger points), OnSuccess/OnFailure, OnTreatment,
OnImpact, OnEating,
OnOpen/OnClose (doors), OnProduceSpawned, OnDeconstructing/OnDeconstructed,
OnEquippedAsProsthetic, OnLatched, OnAbility, attack effects (§4.7),
scripted event and level trigger effects, characters' OnFire, the §14 network event, §7.5
treatment registration and severing by damage.

Assumptions and deviations (to check against the original with the §18 probes):
1. Affliction effects and character per-tick effects run at the start of
   `TickSet::StatusEffects` (after every character's update) instead of inside each
   character's update; the order per character is kept.
2. Condition writers outside effects (power, reactor meltdown, inventory combine) fire
   OnBroken when the item loop next checks the item (before and after its components);
   writes by effects fire it immediately.
3. Item positions: the contained pose or the rect centre; loose bodies are not read yet.
4. NearbyItems walks the item list also for the powered fast path (order may differ
   between powered items); structures match only the `structure` keyword (prefab names are
   not kept); limbs match by limb type name; item `Name` conditionals use the prefab `name`
   attribute (not localised).
5. Damage calls do not pass "no stacking" for `setvalue` afflictions (the health container
   has no such parameter yet); the `poisoned` tag rule of §7.1 needs talents.
6. Overrides are resolved per application (a copy of the override with the original's
   type, targets and filters), not enabled and kept on the override object.
7. The coroutine delta time of §8.2 is the fixed step (the simulation has no frame time).
8. Properties the simulation does not model are kept in a property bag per target
   (initial value: the prefab element's attribute, else the original's default); names
   outside the vanilla set are "not found" (§6.2).
9. `<RequiredItem>` reads `items`/`identifiers`/`identifier`/`item` and
   `excludeditems`/`excludedidentifiers` (vanilla usage; the attribute set belongs to the
   future items spec).
10. Particle-emitter targets (§4.1 step 10, §12.3) are skipped (no emitter properties).

## Ledger notes (to apply)

Ledger `ledger/statuseffects.toml`, status `studying`, `source = "reference"`:

- `S/StatusEffects/StatusEffect.cs` — append: "Format, attribute → property-effect
  classification, target validity, nearby search, entry points, core apply order, intervals,
  lifetime/one-shot, property writes, afflictions/reductions, duration list, spawns, other
  actions, overrides. (spec: docs/specs/status-effects.md §2–§11, §13, §15)"
- `S/StatusEffects/DelayedEffect.cs` — replace notes: "Delayed enqueue (single/list),
  processing, follow position, ReachCursor. (spec: docs/specs/status-effects.md §9;
  docs/specs/game-loop.md §3.6)"
- `C/StatusEffects/StatusEffect.cs` — status `studying`: "Sounds, particle emitters, Steam
  timeline, looping sounds. (spec: docs/specs/status-effects.md §12)"

Ledger `ledger/serialization.toml`:
- `S/Serialization/SerializableProperty/SerializableProperty.cs` — append: "Property table =
  all public readable properties; reads/writes/conversions; fast paths incl. stacking
  SpeedMultiplier/HealthMultiplier. (spec: docs/specs/status-effects.md §6)"
- `S/Serialization/ISerializableEntity.cs` — status `studying`: "Property bag interface of
  effect targets. (spec: docs/specs/status-effects.md §6.2)"
- `S/Serialization/XMLExtensions.cs` — append: "ParseToObject value typing. (spec:
  docs/specs/status-effects.md §6.1)"

Ledger `ledger/items.toml` (status `studying`, notes appended):
- `S/Items/Item.cs` — "Effect target building, property objects, overrides, apply-status-effect
  event client read. (spec: docs/specs/status-effects.md §2.12, §4.1, §4.11, §14.1)"
- `S/Items/Components/ItemComponent.cs` — "Effect lists, inheritstatuseffectsfrom, broken
  check, user handling, attack multiplier. (spec: docs/specs/status-effects.md §2.1, §4.2)"
- `S/Items/Components/ItemContainer.cs` — "Containable rule effects, OnInserted/OnRemoved,
  auto-inject. (spec: docs/specs/status-effects.md §4.3, §3.2)"
- `S/Items/RelatedItem.cs` — "Required item rules as used by effects. (spec:
  docs/specs/status-effects.md §4.10)"
- `S/Items/ItemEventData.cs` — "Apply-status-effect event data. (spec:
  docs/specs/status-effects.md §14.1)"

Ledger `ledger/characters.toml`:
- `S/Characters/Character.cs` — "ApplyStatusEffects targets and cascade; effect call sites;
  stacked speed/health multipliers. (spec: docs/specs/status-effects.md §3.2, §4.4, §6.5)"
- `S/Characters/Limb.cs` — "Limb effect targets and update. (spec:
  docs/specs/status-effects.md §3.2, §4.5)"

Ledger `ledger/items.toml` (server side):
- `V/Items/Item.cs` — append: "Apply-status-effect event write. (spec:
  docs/specs/status-effects.md §14.1)"

Ledger `ledger/events.toml`:
- `S/Events/EventActions/StatusEffectAction.cs` — "Applies effects to event targets. (spec:
  docs/specs/status-effects.md §3.2, §4.7)"

Ledger `ledger/root.toml`:
- `S/Enums.cs` — "ActionType values, OnDeath alias. (spec: docs/specs/status-effects.md §3.1)"
