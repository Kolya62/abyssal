# Talents, part 1: experience, levels, talent points, reset

Rules for the numbers on the info that drive talents: experience, level, talent points,
refund points and the reset count, plus the talent reset (respec).

## Sources

- `S/Characters/CharacterInfo.cs` (experience, level arithmetic, talent points, refund,
  reset count, load/save attributes, skill-gain talent hooks)
- `S/Characters/Character.cs` (talent reset on the character, `#region Talents`)
- `C/Characters/CharacterInfo.cs` (experience-changed hook, client "+EXP" message,
  reset-popup flag), `C/GUI/TabMenu.cs` (`OnExperienceChanged`)
- `V/Characters/CharacterInfo.cs` (server experience event, log)
- Experience sources: `S/Events/Missions/Mission.cs`, `C/Events/Missions/Mission.cs`,
  `V/Events/Missions/Mission.cs`, `S/StatusEffects/StatusEffect.cs` (`<GiveExperience>`),
  `S/Events/EventActions/GiveExpAction.cs`, `T/Abilities/CharacterAbilityGiveExperience.cs`,
  `T/Abilities/CustomAbilities/CharacterAbilityByTheBook.cs`, `S/Characters/HumanPrefab.cs`,
  `S/DebugConsole.cs` (`giveexperience`)
- Additional points: `T/Abilities/CharacterAbilityGiveTalentPoints.cs`,
  `CharacterAbilityGiveTalentPointsToAllies.cs`,
  `S/DisembarkPerks/PerkBehaviors/GiveTalentPointPerk.cs`
- Data: `Content/NPCPrefabs/SpecialNpcs.xml` (`experiencepoints` on NPC characters),
  `Content/Items/Medical/buffs.xml` (`<RefundTalents>`), `Content/disembarkperks.xml`

## 1. Info fields

| Field | Type | Range / rule | Saved as (`save-format.md` §5.9.1) |
|---|---|---|---|
| experience E | int | ≥ 0 in practice (setting a negative value is ignored, §3.2) | `experiencepoints` |
| additional talent points A | int | **clamped to 0…100** on every assignment | `additionaltalentpoints` |
| refund points | int | assignment keeps **min(value, 100)**; no lower clamp | `refundpoints` |
| reset count | int | clamped 0…100 on assignment | `talentResetCount` |
| missions completed since death | int | +1 per completed mission (`missions.md` §6.6 step 5), 0 on death | `missionscompletedsincedeath` |
| unlocked talents, resettable extra talents | identifier sets | `02-trees-and-unlocking.md` | `Talents` |
| saved stat values | map | `05-stats-and-effects.md` §2 | `savedstatvalues` |
| "show reset popup on open" | bool, client only | default **true**; not saved | — |

The clamps apply on load too (the loader assigns through the same setters).

## 2. Levels and talent points

### 2.1 Thresholds

The step from level L to L + 1 costs `450 + 500·L` experience
(`// Matches original behaviour: base 450, +500 per level`). The level for experience E is
the largest n with `Σ_{i<n} (450 + 500 i) = 450 n + 250 n (n − 1) ≤ E`, found by walking
up from level 0 (integer arithmetic). Level 0 for E < 450; never negative.

Derived per-level values for the current level n:

- requirement of the current level `R_n = 450 n + 250 n (n − 1)`;
- requirement of the next level `R_{n+1} = R_n + 450 + 500 n`;
- progress towards the next level = `(E − R_n) / (R_{n+1} − R_n)` (single precision);
- "experience still needed for level m" = 0 if the current level ≥ m, else `R_m − E`.

Table (cumulative): L1 450, L2 1 400, L3 2 850, L4 4 800, L5 7 250, L6 10 200,
L7 13 650, L8 17 600, L9 22 050, L10 27 000.

### 2.2 Talent points

- **total** = level + A;
- **available** = max(total − |unlocked ∩ job tree|, 0) (talents outside the job's tree,
  e.g. from an endocrine booster, cost nothing; without a tree for the job the in-tree
  count is 0);
- **selection budget** in the talent menu and in viability checks: total − |S| (S = the
  selection, which already contains the unlocked in-tree talents, `02` §4).

### 2.3 Additional points

Sources: `CharacterAbilityGiveTalentPoints` (self, first unlock only),
`CharacterAbilityGiveTalentPointsToAllies` (each friendly crew member incl. self, first
unlock only; vanilla `family`), the disembark perk `GiveTalentPointPerk` (each team
character at round start; multiplayer perks, `07-multiplayer.md` §6), the network
(clients receive the server's value), and the save. Every addition goes through the 0…100
clamp.

## 3. Gaining experience

### 3.1 The gain rule (`GiveExperience(amount)`)

1. m := 1 + the character's stat `ExperienceGainMultiplier` (0 without a character).
2. amount := truncate-toward-zero(amount × m) (single precision).
3. amount < 0 → **nothing** (no change, no message). 0 is accepted (no visible change; the
   hooks still run with equal old/new values, so no message).
4. E += amount; run the experience-changed hook (§3.3).

There is **no** check for overflow; Abyssal uses wrapping-free saturating i32 addition
(`AGENTS.md`: untrusted data never panics), which equals the original for every value
the original can reach without overflow.

### 3.2 Setting experience (`SetExperience(v)`)

v < 0 → ignored. Else E := v and the hook runs. Used by the talent reset (§6.3), the
multiplayer client (server value) and the server's respawn retention.

### 3.3 Experience-changed hook

- **Client** (single player included): if a character is controlled and its team differs
  from the info's team → stop. The tab menu's talent area refreshes (`06-ui.md` §5) only
  when the info's character is the controlled one. If the new value is higher: a floating
  message on the info's character (`character-hud.md` §10.7): text
  `"+[value] " + text(experienceshort)`, colour `GUIStyle.Blue` (style colour `Blue`),
  merge identifier `exp`, value = the increase, the message sound only when that character
  is the controlled one.
- **Server**: if the character exists and is not removed and the value changed: a server
  log line (type Talent) and an "update experience" entity event (`07-multiplayer.md`).

### 3.4 Sources of experience

| Source | Amount | Gain rule? | Spec |
|---|---|---|---|
| Completed mission (campaign only) | per crew member: truncate(A × individual multiplier), A from the mission formula with the crew's `MissionExperienceGainMultiplier`; individual multiplier from `OnAllyGainMissionExperience` (every **other** session crew member's talents) then `OnGainMissionExperience` (own talents) | yes | `missions.md` §6.6 step 3; examples `08-examples.md` §3 |
| `<GiveExperience amount>` in a status effect (authority) | amount | yes | `status-effects.md` §11.6 |
| Event action `GiveExpAction` | amount | yes | `event-actions.md` |
| Ability `CharacterAbilityGiveExperience` | amount, or "to reach level" + amount | yes | `04-catalogue.md` A.12 |
| Ability `CharacterAbilityByTheBook` | `experienceamount` per handcuffed enemy to each friendly crew member | yes | `04-catalogue.md` A.46 |
| NPC human prefab (`experiencepoints` on the prefab) | at creation of the NPC's info | yes (no character yet → m = 1) | outpost NPC spec (future) |
| NPC character element with `experiencepoints` | loaded directly | no (load) | `save-format.md` §5.9.1 |
| Console `giveexperience <amount> [character]` (cheat) | invariant-culture integer | yes | `06-ui.md` §7 |
| Multiplayer server event / respawn retention | set | no (set) | `07-multiplayer.md` |

Experience is never gained from skills, repairs or kills directly; only through the
sources above (vanilla talents add kill/repair rewards through abilities).

## 4. Skill gain hooks (pointer)

Talent stats in skill gain (`SkillGainSpeed`, per-skill gain speed, `ExtraLevelGain`), the
`GainSkillPastMaximum` flag and the "gain skill point" triggers are part of
`character-info.md` §4.6. The ability object for those triggers is described in
`03-abilities.md` §5 (`OnGainSkillPoint`): value = max(increase, 1), the skill identifier,
the character whose skill rose, and whether the gain came from an ability.

## 5. Refund points

- Added by `<RefundTalents>` in a status effect (+1, authority, `status-effects.md`
  §11.6; vanilla: the `mindwipe` item in `Content/Items/Medical/buffs.xml`, used on a
  character),
  and by the network (`07-multiplayer.md`).
- Adding refund points on a client (single player included) sets "show reset popup on
  open" := true; on the server it sends an "update refund points" event.
- Spent by the talent reset (§6), one per reset.

## 6. Talent reset (respec)

Started from the reset popup's hold-to-confirm button (`06-ui.md` §4), or on a client by
the server's "confirm refund" event.

### 6.1 Steps (`RefundTalents`)

1. Refund points ≤ 0 → nothing.
2. keep := the unlocked talents **outside** the job's tree, in the unlocked-set order,
   minus every identifier in the resettable-extra set. (No tree for the job → keep is
   empty, so all extra talents are lost.)
3. Clear the unlocked set. Clear **all** saved stat values (every type and identifier,
   including counters such as `machinemaniac_counter`, `LockedTalents`, apprenticeship
   and quest stats) — without the per-type change notification.
4. If the info has a character: reset the character (§6.2) with reduction = the reset
   count **before** this reset.
5. Refund points −1; reset count +1 (clamped ≤ 100).
6. Re-add keep: without a character, put the identifiers back into the unlocked set; with
   a character, give each talent with "adding first time" = true (`02` §7), so their
   one-time effects run again (and the unlock message shows).
7. Network: an entity event "confirm refund" (a client sends it to the server; the server
   to clients).

The resettable-extra set itself is **not** cleared (stale identifiers stay in it; they
only matter if the same talent is unlocked again, when it is written with
`resettable="true"`).

### 6.2 Character reset (`ResetTalents(reduction)`)

1. Remove every talent instance (their mutable state is lost).
2. Clear the character's ability resistances, its own ability flags (flags coming from
   afflictions are not touched) and its temporary stat values.
3. Remove every affliction whose prefab type is `talentbuff` (removal by predicate, which
   ignores irremovability: `character-health.md` §19).
4. Experience reduction (§6.3).

Not undone: item talent stats already applied to items, submarine upgrades, campaign
metadata, money, additional talent points given to the crew, recipes (those vanish with
the instances), status effects already running.

### 6.3 Experience reduction (quirk, reproduce)

Repeat `reduction` times: L := current level; if L = 0 stop; else SetExperience(E −
(450 + 500·L)). Because the subtracted step is the cost of the **next** level (L → L+1),
not of the current one, and because a negative result is ignored by SetExperience:

- the result can drop **two** levels (E = 7 250, level 5: 7 250 − 2 950 = 4 300 → level 3);
- it can drop **none** (E = 1 400, level 2: 1 400 − 1 450 < 0 → ignored; the loop keeps
  trying with the same values);
- the first reset never reduces anything (reset count 0).

The warning in the reset popup promises `min(reset count, level)` fewer points
(`tab-menu.md` §8.3); the real reduction follows the rule above. Worked numbers:
`08-examples.md` §2.

## 7. Edge cases

- Experience gained while no character exists (hired crew in the campaign, NPC infos):
  m = 1 (no stats without a character); no client message (no character to show it on).
- `ExperienceGainMultiplier` below −1 makes every gain negative → ignored.
- A level-target ability on a character already at or above the level gives `amount`
  alone (normally negative in vanilla → ignored), `08-examples.md` §5.1.
- Additional points above 100 are lost silently; a save with `additionaltalentpoints="250"`
  loads as 100 (written back as 100: a deliberate original behaviour, not a round-trip
  break).

## Abyssal notes

- Experience arithmetic is integer except steps 1–2 of §3.1 (single precision, then
  truncation toward zero): use `f32`, not `f64`.
- The "show reset popup on open" flag belongs to the client-side view model of the info.

## Test plan

1. Thresholds and progress: E ∈ {0, 449, 450, 1 399, 1 400, 2 850, 27 000}; levels 0, 0,
   1, 1, 2, 3, 10; progress at 0 = 0, at 925 = 0.5.
2. Gain: amount 10 with `ExperienceGainMultiplier` 0.15 → 11 (11.5 truncated); amount 100
   with 0.15 → 115 (single-precision product is exactly 115.0); with −1.5 → ignored.
3. Talent points: level 3, A 2, 4 in-tree unlocked + 1 extra → total 5, available 1.
4. Reset: E 7 250 with reset count 1 → 4 300; E 1 400 with reset count 1 → 1 400; reset
   count 0 → no change; refund points 0 → nothing at all.
5. Clamps on load: `additionaltalentpoints="-3"` → 0, `refundpoints="250"` → 100,
   `talentResetCount="-1"` → 0.
