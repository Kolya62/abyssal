# Medical items and treatment (behaviour spec)

Status: spec for implementation. Game version 1.15.40.0.

Scope: every way a medical item reaches a character — the health interface treatment
(`ApplyTreatment`), melee use (bandages, syringes stabbed into someone), projectiles (syringe
gun darts, thrown syringes), self-use of held consumables, and the AI's treatment call — with
the skill roll, the order of status-effect types, the target rules that decide who receives an
effect (patient, limb, healer, item), inherited effect lists, the guards that keep an item from
acting twice, network events and cooldowns, plus worked examples with vanilla items.

Not here (linked): what the effects do (`status-effects.md` §5–§8: targets, duration list,
`<ReduceAffliction>`, multipliers), affliction semantics (`afflictions.md`, `character-health.md`
§5, §7.5, §15), suitable-treatment tables (`afflictions.md` §8, `character-health.md` §15.3),
the health window UI and its drag/drop (`character-hud.md`, `inventory-hud.md` §8.5, §8.6),
melee swings (`handheld-weapons.md` §4), ranged weapons (`handheld-weapons.md` §3),
projectile hits (`projectiles.md` §8), CPR (`cpr-and-dragging.md`), skill gain values (character
info / skills spec), AI choice of treatment (AI spec).

Prefixes: `S/` = `Barotrauma/BarotraumaShared/SharedSource`, `C/` =
`Barotrauma/BarotraumaClient/ClientSource`, `V/` = `Barotrauma/BarotraumaServer/ServerSource`.

## Sources

- `S/Items/Item.cs` (`ApplyTreatment`, `Use`, `UseItemComponent`, treatment ability object)
- `S/Items/ItemPrefab.cs` (`UseInHealthInterface`, `UseInHealthInterfaceMinHandsRequired`,
  `RequireAmputableLimb`)
- `S/Items/Components/ItemComponent.cs` (`DegreeOfSuccess`, `ApplyStatusEffects` incl. the
  character-target substitution and the broken check, `inheritstatuseffectsfrom`,
  `inheritrequiredskillsfrom`)
- `C/Items/Item.cs` (treatment event write), `C/Items/ItemEventData.cs` (limb index)
- `V/Items/Item.cs` (treatment event read and validation)
- `C/Characters/Health/HealingCooldownClient.cs`, `V/Characters/Health/HealingCooldownServer.cs`
- `C/Characters/Health/CharacterHealth.cs` (only: `OnItemDropped`, recommended-treatment
  buttons — the entry points into `ApplyTreatment`)
- `S/Characters/Character.cs` (only: `CanBeHealedBy`, Health key selection)
- `S/Characters/AI/Objectives/AIObjectiveRescue.cs` (only: the call into `ApplyTreatment`)
- `S/Items/Components/Holdable/MeleeWeapon.cs`, `S/Items/Components/Projectile.cs`,
  `S/Items/Components/Holdable/RangedWeapon.cs` (only as routes; owned by their specs)
- `S/Enums.cs` (`OnTreatment`, `OnApplyTreatment` ability type)
- Install: `Content/Items/Medical/medical.xml`, `buffs.xml`, `poisons.xml`,
  `Content/Items/Tools/tools.xml` (`syringegun`), `Content/Afflictions.xml`

---

## 1. Terms and data

- **Healer** (user) and **patient** (target character). Self-treatment: both the same.
- **Treatment item**: an item whose prefab has `useinhealthinterface="true"`.
- **Degree of success** `DoS(component, healer)` = ((mean over the component's required skills
  of (healer skill − required level)) + 100) / 2 / 100; no required skills → 1.0; no healer →
  error message, analytics, 0.0. Unclamped (skill 200 vs 40 → 1.3).
- **Skill roll**: success iff an **unsynced** draw `Range(0, 0.5)` < `DoS`. The draw is in
  [0, 0.5), so `DoS` ≥ 0.5 always succeeds, `DoS` ≤ 0 always fails, otherwise
  P(success) = 2·`DoS`. Examples: skill = requirement → 0.5 → always; 20 below → 0.4 → 80 %.

### 1.1 Item prefab attributes

| Attribute | Default | Meaning |
|---|---|---|
| `useinhealthinterface` | false | Item can be applied through the health interface. |
| `useinhealthinterfaceminhandsrequired` | 1 | Healer's functional hand count needed. |
| `requireamputablelimb` | false | Only on an amputable limb (§2.2). |
| `requireaimtouse` | per item | Melee/self use needs Aim held (`interaction.md` §10). |
| `<SuitableTreatment>` | – | AI/HUD suggestion data only (`afflictions.md` §8); not read by the treatment itself. |

Component attributes: `<RequiredSkill identifier level>` children (the skill roll),
`inheritstatuseffectsfrom="<ComponentName>"` and `inheritrequiredskillsfrom="<ComponentName>"`
(§3), `characterusable` (Holdable: may the holder use it with the Use input).

### 1.2 Effect types involved

| Type | When (treatment routes) | dt |
|---|---|---|
| `OnSuccess` / `OnFailure` | the skill roll's result: health interface (§2), melee hit, projectile hit | 1 |
| `OnUse` | health interface (after the conditional type); melee hit (after it); self-use (Item.Use, before nothing) | 1 (self-use: the tick dt) |
| `OnTreatment` | health interface only, after `OnUse` | 1 |
| `OnImpact` | projectile/thrown hit (syringe stun) | 1 |

---

## 2. Health-interface treatment (`ApplyTreatment(healer, patient, limb)`)

### 2.1 Algorithm

1. Patient dead → nothing. Item not usable in the health interface → nothing. Healer present
   and its functional hand count < the minimum → nothing. `requireamputablelimb` and no limb →
   nothing.
2. If the item's package is the vanilla core package: one **unsynced** draw `Range(0, 1)`;
   < 0.05 → analytics design event (no gameplay effect, but the draw happens).
3. **[client]** If the healer is the controlled character: if the local treatment cooldown is
   running → stop; else start it (0.5 s, wall clock). **[multiplayer client]** send the
   treatment event (§2.3) and stop: the server applies it.
4. For each component of the item, **in component order**:
   1. If the component lacks required contained items (UI message for the controlled healer)
      → skip it.
   2. Skill roll (§1) with this component's required skills → type T = `OnSuccess` or
      `OnFailure`.
   3. **[client]** play the component's T sounds and `OnUse` sounds (`world-audio.md`).
   4. "Was used" := true.
   5. Apply the component's effects of type T, then `OnUse`, then `OnTreatment`, each with
      dt 1, character = patient, limb = the given limb, use target = patient, user = healer
      (§4 for who actually receives each effect).
   6. **[server]** three "apply status effect" entity events (T, `OnUse`, `OnTreatment`) with
      the patient, limb and use target.
   7. Remember a removal if the component is delete-on-use.
5. With a healer: talent hook `OnApplyTreatment` (ability object: healer, patient, item, limb).
6. Queue the item for removal if any component was delete-on-use. (Vanilla consumables remove
   themselves through `OnBroken` `<Remove/>` instead, §4.2.)

Each component rolls independently: an item with two components rolls twice (the second
usually does nothing because of §4.2).

### 2.2 Entry points and the limb

All produce one call `ApplyTreatment(healer, patient, limb)`:
- **Health window drop** (`character-hud.md`, `inventory-hud.md` §8.5): the item dropped onto
  the open health window (or the own portrait for self-treatment; dropping outside the window
  is refused unless the mouse position is ignored). If the item was not in the healer's own
  inventory, bots are told the item was taken (hook). Dead patient / not a treatment item →
  refused (counts as handled). With the mouse used, the hovered limb health becomes the
  selected one. Too few hands → UI warning ("Warning.RequiresUserIntactHand" or the plural
  form with `[count]`), nothing applied.
  - `requireamputablelimb`: limb = the first ragdoll limb (limb order) whose health index is
    the selected one, amputable, not severed and not replaced by a prosthesis; none → warning
    "Warning.NothingToAmputate" (the selected health has an amputable limb) or
    "Warning.RequiresLimbSelection"; nothing applied.
  - otherwise: limb = the first limb (limb order) whose health index is the selected one, else
    the **main limb** (usually the torso).
- **Recommended-treatment buttons** in the health window: find the first matching item in the
  healer's inventory (AI medical-item search, hook) and apply it to the first limb of the
  selected limb health (may be none → limb-target effects get nothing).
- **Quick use** (number key / double click with a health window open, `inventory-hud.md`
  §8.6, §8.9): same as a drop with the mouse position ignored.
- **AI rescue** (AI spec): the bot applies the item to the limb that carries the affliction it
  treats (`GetAfflictionLimb`).
- Server: from the client event (§2.3).

The health window opens on a patient through the **Health** input (`interaction.md` §5, §12):
`CanBeHealedBy` = healer not climbing, can interact, has a hand left; patient uses a health
window that is not disabled; patient friendly to the healer **or** draggable by the healer
(`cpr-and-dragging.md` §2.2); within 160 px (no visibility check). Pressing Health on a focused
patient selects it (the healer's selected character, which is what the server checks) and
**[client]** starts the treatment cooldown and opens its window; pressing it again (same
character) deselects and closes.

### 2.3 Network

- **Client → server** item event "treatment": patient entity id (u16), limb index (byte: the
  index of the limb in the patient's limb array, `255` when there is no limb or no array).
- **Server read**: refuse if the client has no character or cannot interact with the item
  (`interaction.md` §3.4: the item must be reachable, normally in the inventory). Read both
  fields. Refuse while the client's server-side cooldown runs (0.4 s per client, wall clock;
  expired entries pruned on every check). Refuse if the id is not a character, or the patient
  is neither the client's own character nor its **selected character**. Start the cooldown.
  Limb = the indexed limb if the index is in range, else none. Server log line "<name> used
  item <item>" (with "(contained items: …)" when the item contains anything). Then §2.1 with
  the client's character as healer.
- The server's three status-effect events reproduce the effects on clients (`status-effects.md`
  §14.1); the item's removal is a normal entity removal.

## 3. Other routes

### 3.1 Melee use (bandages and syringes in hand)

Vanilla bandages, plastiseal, antibiotic glue and all syringes have a `<MeleeWeapon
HitOnlyCharacters="true" reload="1.0">`. Aiming and using swings; the swing itself applies
**no** effects (`handheld-weapons.md` §4.3 step 6). A hit on a limb (the user's own limbs are
not hit; friendly targets are hit except by bots fighting another enemy, `handheld-weapons.md`
§4.5) → next tick: the attack (none for medical items), then the
skill roll with the MeleeWeapon's required skills, then **T** and **OnUse** with patient = the
hit character, limb = the hit limb, use target = the hit character, user = the swinger
(`handheld-weapons.md` §4.6). No `OnTreatment`, no treatment cooldown, no selection needed.
Self-treatment through melee is impossible (own limbs are ignored).

### 3.2 Projectiles (syringe gun darts, thrown syringes)

Syringes also have `<Projectile characterusable="false" sticktocharacters="true"
launchimpulse="18" inheritstatuseffectsfrom="MeleeWeapon"
inheritrequiredskillsfrom="MeleeWeapon" launchrotation="-90">`. Fired from the `syringegun`
(a `RangedWeapon` holding one syringe; its own required skills weapons 20, medical 30 drive its
spread and failure roll, `handheld-weapons.md` §3) or thrown, the syringe hits like any
projectile (`projectiles.md` §8): skill roll with the **inherited** required skills (the
syringe's medical requirement, against the shooter), then T and `OnImpact` with the hit
character/limb and use target = the character; it sticks to the character
(`projectiles.md` §10).

### 3.3 Self use (held consumables)

Holdables that the holder may use (`characterusable` not false; e.g. food and drinks in
`buffs.xml`) run `Item.Use`: refused without Aim when the item requires it, or when broken
(unless allowed); each component that auto-activates on use and has its contained items is
used; if its `Use` reports success → "was used", **[client]** `OnUse` sounds, `OnUse` effects
with the tick dt, character = the user, use target = whatever the caller passed (usually none),
user = the user; delete-on-use queues removal. No skill roll, no `OnSuccess`/`OnFailure`.
Saline and blood packs have `characterusable="false"`: health interface only.

## 4. Who receives an effect, and the broken guard

### 4.1 Targets

The component's effect application (`status-effects.md` §4) gets: character, limb, use target,
user. One substitution happens first: if a user is given and the effect targets `Character` but
**not** `UseTarget`, the character passed to the effect is the **user** (the healer), not the
patient. So in treatments:
- `target="UseTarget"` → the patient (use target);
- `target="Limb"` → the given limb (the patient's);
- `target="Character"` → the **healer** (deliberate: melee weapons' self-buff effects);
- `target="This"` → the item (condition changes, removal).

### 4.2 Broken guard (prevents double application)

When applying one type's effect list, the item's "broken" state (condition ≤ 0) is read
**once, before the list**: while broken, every effect in the list is skipped unless it is
`AllowWhenBroken` or of type `OnBroken`. Effects that reduce the item's condition make the
healer the user of the item's `OnBroken` effects (all components).

Consequence for vanilla syringes (MeleeWeapon + Projectile with inherited lists, i.e. the
**same** effect objects in both components): through the health interface the MeleeWeapon
rolls first; its `OnSuccess`/`OnFailure` list starts with `This Condition="-100"
setvalue="true"` → condition 0 → `OnBroken` `<Remove/>` queued; the rest of that list still
applies (broken was read before the list). Its `OnUse` and `OnTreatment` lists are then skipped
(broken), and the Projectile component's inherited lists are all skipped. Net: one application.
For the bandage (MeleeWeapon only), `OnSuccess` runs before `OnUse`, whose condition −100
breaks and removes it.

A removed item stays the "entity" of duration entries (its tags keep counting for the
`medical` multiplier); entries targeting the item drop it and keep the limb/patient
(`status-effects.md` §8.2 step 2).

## 5. Consequences on the patient (links)

- `<ReduceAffliction>` with duration: per tick, reduce × dt × (1 + patient's
  `MedicalItemEffectivenessMultiplier`) × (1 + healer's `MedicalItemApplyingMultiplier`) for
  items tagged `medical` (`status-effects.md` §7.1, §7.4). Treatment type = the effect's type
  (the item is usable in the health interface), so successes/failures are stamped on the
  reduced afflictions (`character-health.md` §7.5).
- Afflictions applied by treatment items register as treatments (`status-effects.md` §7.5).
- Healer's medical skill gain by the health change, karma (server), AI "healed by" notice:
  `status-effects.md` §7.4 hooks.
- Duration entries count ticks in f32: 20 s → 1201 ticks, 10 s → 601, 2 s → 121
  (`status-effects.md` §8.2).

## 6. Vanilla treatment items (selection)

| Item (identifier) | Component, skill | Success (per s, duration) | Failure | Use cost |
|---|---|---|---|---|
| Bandage (`antibleeding1`) | Melee, medical 40 | Limb: bleeding −1.5, burn −0.75, 20 s | −1.125, −0.6 | `OnUse` condition := −100 |
| Plastiseal (`antibleeding2`) | Melee, medical 25 | Limb: bleeding −4, burn −5, 10 s | −3, −3.75 | `OnUse` −100 (set) |
| Antibiotic glue (`antibleeding3`) | Melee, medical 55 | Limb: bleeding −30, burn −7.5, 2 s; infection −0.75, 30 s; organdamage +0.6, 5 s | −20, −5; −0.5; +1.8 | `OnUse` condition −12.5 (8 uses) |
| Morphine (`antidama1`) | Melee + Projectile, medical 50 | Patient: damage −2, burn −0.1, oxygenlow +1, opiate addiction +1, overdose +1, withdrawal −3.75, amputation trauma −2, 20 s | damage −1.25, …, oxygenlow +1.5 | `OnSuccess`/`OnFailure` condition := −100 |
| Fentanyl (`antidama2`) | Melee + Projectile, medical 72 | damage −15, burn −1, oxygenlow +5, overdose +5 (5 s); addiction +1, withdrawal −4, amputation −3 (25 s) | −10, −0.75, +7.5, +8; +3, −4, −1.5 | same |
| Saline (`antibloodloss1`) | Holdable (not usable), medical 40 | Patient: bloodloss −2.5, 10 s; limb infection −0.5, 10 s | −1.25; −0.3 | `OnUse` −100 (no dt) |
| Blood pack (`antibloodloss2`) | Holdable (not usable), medical 40 | Patient: bloodloss −8, 15 s | −4 | `OnUse` −100 (no dt) |

Syringes also stun on impact: `OnImpact UseTarget multiplyafflictionsbymaxvitality
AllowWhenBroken` `stun 0.1`. Syringe gun: `RangedWeapon` (weapons 20, medical 30), container
capacity 1 for items tagged `syringe`, stack 4.

## 7. Order within the tick

| Stage | Treatment work |
|---|---|
| Input / interaction (`interaction.md` §15) | Health key selection; **[client]** health-window drop → `ApplyTreatment` immediately (single player) or the event |
| Network read (server) | treatment event → `ApplyTreatment` immediately |
| Items (melee weapon impact queue) | melee hit → T, `OnUse` (`handheld-weapons.md` §4.6) |
| Items (projectile impacts) | dart hit → T, `OnImpact` |
| Status effects (`TickSet::StatusEffects`) | duration entries act; an entry created earlier in this tick acts this tick (characters) or next (items), `status-effects.md` §8.2 |
| Health | afflictions update, bleeding → bloodloss, vitality |

## 8. Constants

| Value | Meaning |
|---|---|
| [0, 0.5) unsynced | skill roll draw |
| 0.05 | analytics sample rate (unsynced draw; vanilla package items only) |
| 0.5 s | client treatment cooldown (wall clock, controlled healer only) |
| 0.4 s | server treatment cooldown per client (wall clock) |
| 160 px | Health-key reach (`CanBeHealedBy`) |
| 255 | "no limb" index on the wire |
| 1 | dt passed to every treatment effect type |

## 9. Worked examples

### 9.1 Bandage on a bleeding arm (Humpback, health window)

Patient: human crew member in Humpback's crew quarters with `bleeding` 20 on limb health 2
(LeftArm) from a bite (`character-health.md` §5.6 A). Healer: medical skill 40, no talents,
stats 0, selects the patient with Health (within 160 px), drags a bandage onto the left arm in
the patient's health window.
1. Single player: patient alive, item usable, healer has 2 hands ≥ 1. One unsynced analytics
   draw. Cooldown 0.5 s started.
2. MeleeWeapon: no contained-item requirement. DoS = ((40 − 40) + 100)/200 = 0.5 → the draw in
   [0, 0.5) is always < 0.5 → **OnSuccess**.
3. OnSuccess list (broken read: false): effect `This, Limb`, duration 20 s → one duration entry
   with targets [bandage, the first limb of health 2 in the ragdoll's limb order]. Then the
   OnUse list: condition := −100 → 0 → broken → `OnBroken` `<Remove/>` (bandage queued for
   removal; the healer becomes the OnBroken user). OnTreatment: none.
4. Duration entry per tick (1201 ticks): bandage target dropped once removed; limb: bleeding on
   health 2 −1.5 × (1/60) = −0.025 per tick (multipliers 1), burn −0.0125 (none present).
   With the natural bleeding decay of 0.1/s (`character-health.md` §8.1): strength 20 →
   0 after 20 / (1.5 + 0.1) = **12.5 s (750 ticks)**; the remaining 451 ticks reduce nothing.
   Bloodloss gained meanwhile ≈ ∫(20 − 1.6 t)/60 dt over 12.5 s = 2.08 (before its own 0.1/s
   decay).
5. Healer skill: medical skill adjusted by the vitality gained (bleeding 20 = 2 vitality on the
   arm), `status-effects.md` §7.4 hook.

Same with a healer of medical skill 20: DoS 0.4 → P(success) 0.8; on failure the entry reduces
bleeding by 1.125/s → 20 / 1.225 ≈ 16.3 s.

Multiplayer: the client sends (patient id, limb index of that limb), the server checks the
healer has the patient selected and the bandage is reachable, starts its 0.4 s cooldown and runs
the same algorithm; clients receive the three effect events.

### 9.2 Morphine through the health window (two components)

Healer medical 30, patient with 40 `damage`-type afflictions on the torso.
1. MeleeWeapon (medical 50): DoS = (30 − 50 + 100)/200 = 0.4 → success with p 0.8; say failure.
2. OnFailure list (broken read false): `This Condition -100 setvalue` → broken, OnBroken remove
   queued; `UseTarget` duration 20 entry (damage −1.25/s, oxygenlow +1.5/s, …); the sound effect
   (conditional entity type Character on the patient). OnUse list: skipped (broken).
   OnTreatment: none.
3. Projectile component: its own skill roll (second unsynced draw); its inherited lists are
   skipped (broken). Total: one 20 s entry.

### 9.3 Syringe gun dart

Shooter weapons 20 / medical 30 with a morphine syringe loaded. The gun's failure roll uses the
gun's skills (`handheld-weapons.md` §3.3 step 3); the dart flies, hits the patient's torso:
skill roll with morphine's inherited medical 50 → DoS 0.4; T list then OnImpact: `stun 0.1 ×
max vitality/100` = 0.1 (human) and, on success, the 20 s morphine entry on the patient; the
dart's condition −100 → removed after it stuck.

## 10. Edge cases and quirks (reproduce)

1. Each component of the item rolls the skill independently and consumes an unsynced draw
   even when its lists are skipped.
2. Effects with `target="Character"` on treatment items hit the **healer**.
3. The analytics draw shifts the unsynced stream only for vanilla-package items.
4. The client cooldown is skipped for non-controlled healers (AI in single player); the server
   cooldown is per client only (bots have none).
5. The server accepts treatment of any **selected** character regardless of distance at the
   time of the event (the selection itself is dropped beyond 200 px, `cpr-and-dragging.md`
   §2.3).
6. The recommended-treatment button may pass no limb (no limb with that health index): limb
   effects then do nothing while `UseTarget` effects still apply.
7. A dead patient is refused through the health interface, but melee and projectile routes
   still apply effects to dead characters (their own rules).
8. Self-treatment through the health window works (patient = healer, no selection needed: the
   server allows the own character).

## 11. Test plan

Unit tests with hand-written item fixtures (no vanilla data):
1. DoS formula: no skills → 1; mean of several skills; unclamped above 1; no healer → 0 and an
   error.
2. Skill roll boundaries with a seeded unsynced RNG: DoS 0.5 always success; 0.25 → threshold.
3. `ApplyTreatment` order: T, `OnUse`, `OnTreatment`, per component in order; delete-on-use;
   refused cases (dead, hands, amputable limb missing, cooldown).
4. Broken guard: a fixture item with two components sharing an inherited list whose first
   effect sets condition to 0 → exactly one application; an `AllowWhenBroken` effect still
   runs.
5. Character-target substitution (§4.1).
6. Limb selection for drops: first limb of the health index, main-limb fallback, amputable rule.
7. Treatment event bytes (id u16, limb byte, 255 for none) and server validation (not
   selected → refused; cooldown 0.4 s).
8. Melee and projectile routes call the same effect application with the right targets (mocked
   component).
9. Install tests (`#[ignore]`): bandage numbers of §9.1 (750 ticks to 0 with decay; 1201-tick
   entry), morphine single application of §9.2.

## 12. UNVERIFIED (running game only)

None.

## 13. Decisions for the user

None.

## 14. Ledger notes (to apply)

- `Barotrauma/BarotraumaShared/SharedSource/Items/Item.cs` — append: "ApplyTreatment (order,
  per-component skill roll, analytics draw, cooldown hook, delete-on-use), Use/UseItemComponent
  for self use. (spec: docs/specs/medical-treatment.md §2.1, §3.3)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/ItemComponent.cs` — append:
  "DegreeOfSuccess, ApplyStatusEffects (character→user substitution, broken guard, OnBroken
  user), inherited status effects and required skills. (spec: docs/specs/medical-treatment.md
  §1, §4)"
- `Barotrauma/BarotraumaServer/ServerSource/Items/Item.cs` — append: "Treatment event read and
  validation. (spec: docs/specs/medical-treatment.md §2.3)"
- `Barotrauma/BarotraumaClient/ClientSource/Characters/Health/HealingCooldownClient.cs` and
  `Barotrauma/BarotraumaServer/ServerSource/Characters/Health/HealingCooldownServer.cs` —
  status `studying`, source `reference`: "Treatment cooldowns 0.5 s client / 0.4 s server per
  client, wall clock. (spec: docs/specs/medical-treatment.md §2.1, §2.3)"
- `Barotrauma/BarotraumaClient/ClientSource/Characters/Health/CharacterHealth.cs` — append:
  "Treatment entry points: item drop, limb choice, amputable rule, recommended treatment
  buttons. (spec: docs/specs/medical-treatment.md §2.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/ItemPrefab.cs` — append: "Health-interface
  attributes. (spec: docs/specs/medical-treatment.md §1.1)"

## Implementation status (Abyssal)

Implemented (2026-12-21) from this spec only:

- `crates/abyssal-sim/src/sim/medical.rs`: the §1.1 prefab attributes (`TreatmentFacts`), the
  degree of success and skill roll (§1), `apply_treatment` (§2.1 steps 1, 2, 4–6: per-component
  roll on the unsynced stream, `T`, `OnUse`, `OnTreatment` with dt 1, delete-on-use), the drop
  limb rule with `requireamputablelimb` (§2.2), and the client entry points
  (`Simulation::treat_limb_health`, `apply_treatment`, `carried_item`). Targets, the
  character→user substitution and the broken guard (§4) are the existing effect application.
- Client: dropping an item on the open health window (`inventory-hud.md` §8.5 step 1) and quick
  use (§8.6) apply it to the hovered/selected limb health; the recommended-treatment buttons
  apply the first carried item of that prefab; the 0.5 s client cooldown; the component's
  success/failure and `OnUse` sounds (`InteractionEvent::Treated`).
- Melee (§3.1) and projectile (§3.2) routes were already implemented with the weapons.
- Tests: `crates/abyssal-sim/tests/dragging.rs` (bandage on a bleeding arm, self-treatment,
  syringe single application through two components, refusals), unit tests in `medical.rs`;
  ignored Humpback test in `dragging_install.rs`.

Not yet (hooks):

- §2.3 network event and the server cooldown (no networking yet).
- The portrait drop, the UI warnings (`Warning.RequiresUserIntactHand`, …), bots told an item
  was taken, the talent hook `OnApplyTreatment`, the cooldown started by the Health key.
- §2.1 step 2: item prefabs do not record their content package, so the analytics draw happens
  for every item, not only for vanilla ones (shifts the unsynced stream for mod items).
