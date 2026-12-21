# Talents, part 2: trees, viability, unlocking, loading

The rules that decide which talents a character may take, how a talent becomes unlocked
and active, and how unlocked talents come back after loading a save or spawning a body.
Data format of talents and trees: `tab-menu.md` §8.3.1 (not repeated).

## Sources

- `T/TalentPrefab.cs`, `T/TalentTree.cs` (trees, sub-trees, stages, predicates,
  viability, selection check, stage states), `T/TalentMigration.cs`
- `T/CharacterTalent.cs` (instance construction, recipes, store items)
- `S/Characters/Character.cs` (`#region Talents`: give, load, reset, has/locked/all
  unlocked; `GetFriendlyCrew`; recipe and store access)
- `S/Characters/CharacterInfo.cs` (unlocked sets, in-tree/outside-tree views, info load
  of `Talents`, `savedstatvalues`)
- `S/GameSession/CrewManager.cs` (`InitializeCharacter` → `LoadTalents`),
  `S/Events/EventActions/SpawnAction.cs`, `S/DebugConsole.cs` (`LoadTalents` callers)
- `T/Abilities/CustomAbilities/CharacterAbilityUnlockApprenticeshipTalentTree.cs`,
  `T/Abilities/CharacterAbilityApplyStatusEffectsToApprenticeship.cs` (apprentice job)
- `C/Characters/Character.cs` (`OnTalentGiven`), `C/GameSession/GameSession.cs` (talent dot)
- `L/Utils/ReflectionUtils.cs` (only for the name lookup note in §1)
- Data: `Content/Talents/TalentTrees.xml`, `Content/Talents/*/Talents*.xml`,
  `Content/NPCPrefabs/SpecialNpcs.xml` (NPC talents in a character element)

## 1. Talent prefabs at runtime

The prefab (`tab-menu.md` §8.3.1) keeps its whole XML element. Only the icon, the name,
the description, the colour override, the tracked stat, `ishiddenextratalent`,
`abilityeffectsstackwithsametalent` and the migrations are read at content load. Its
ability groups, `<AddedRecipe>` and `<AddedStoreItem>` children are read **each time an
instance is built** (§7, `03-abilities.md` §1). Consequences:

- errors in ability data are console errors at that moment, not load errors, and never
  refuse the package;
- an ability or condition element whose name matches no known type is an error **only
  when a character gets the talent**.

Other children of `<Talent>` are ignored. Vanilla 1.15.40.0: 173 talent prefabs, 172 of
them in the six trees; the 173rd, `apprenticeship`, is the showcase talent of the
assistant's `apprentice` sub-tree (`tab-menu.md` §8.3.1).

Migrations (`<Migrations>`, children of any name with a `version` attribute):

| Element | Attributes (defaults) | Effect on an info |
|---|---|---|
| `AddStat` | `stattype` (None), `statidentifier` (empty), `value` (0), `removeondeath` (false) | add `value` to that saved stat (§2.3 of `05`, "change saved stat", not "set") |
| `UpdateStatIdentifier` | `old`, `new` (empty) | every saved stat value (any type) whose identifier equals `old` gets identifier `new` |

A missing `version` or an unknown element name is a content error at **load** (the
migration is skipped). Vanilla: `networking` (UpdateStatIdentifier 1.0.10.0 `networking` →
`all~networking`; AddStat 1.15.12.0 `descendants` StoreBuyMultiplierAffiliated 0.1),
`figurehead` (UpdateStatIdentifier 1.0.10.0 `figurehead` → `all~figurehead`),
`logisticssystems` (AddStat 1.0.10.0 `makeshiftshelf` MaxAttachableCount 3).

## 2. Trees

A tree belongs to a job (prefab identifier = job identifier). Its sub-trees keep file order;
each sub-tree has its stages in file order; "all talents of the tree" = the union of every
stage's talents (showcase identifiers themselves excluded, their member talents included).

Vanilla trees (`Content/Talents/TalentTrees.xml`; stage lists in file order):

| Job | Primary sub-tree (stages: required/max, talents) | Specialisations (4 stages each, 1/1; stage sizes) |
|---|---|---|
| captain | `captain_primary`: 2/6 of 6, 2/6 of 6 | `gunslinger` (1,2,1,1), `skipper` (1,1,2,1), `politician` (1,2,2,1) |
| securityofficer | `security_primary`: 2/6 of 6, 2/5 of 5 | `frogman` (1,2,2,1), `enforcer` (1,2,2,1), `gunner` (1,2,2,1) |
| assistant | `assistant_primary`: 2/6 of 6, 2/6 of 6 | `grayshirt` (1,2,2,1), `apprentice` (showcase of 5,2,2,1), `clown` (1,1,2,1) |
| engineer | `engineer_primary`: 2/5 of 5, 2/5 of 5 | `weaponsengineer` (1,2,1,1), `electrician` (1,2,1,1), `physicist` (1,2,1,1) |
| mechanic | `mechanic_primary`: 2/6 of 6, 2/5 of 5 | `scrapper` (1,2,2,1), `machinist` (1,2,1,1), `brawler` (1,2,2,1) |
| medicaldoctor | `medical_primary`: 2/6 of 6, 2/5 of 5 | `xenologist` (1,2,2,1), `medic` (1,2,2,1), `scientist` (1,2,2,1) |

Every specialisation has `requires` = its job's primary and `blocks` = the other two
specialisations. The talent identifiers per stage are in `08-examples.md` §11.

## 3. Predicates

For a set X of talent identifiers (U or S):

- stage **complete**(X): |stage ∩ X| ≥ required; stage **full**(X): |stage ∩ X| ≥ max;
  stage **touched**(X): stage ∩ X ≠ ∅. (`complete` against U is written "complete for the
  info" below.)
- sub-tree **complete**(X): every stage complete; **full**(X): every stage full;
  **touched**(X): some stage touched. A sub-tree with no stages is complete and full.
- **requirements met**(target sub-tree T, X): every sub-tree of the tree whose identifier
  is in T's `requires` is complete(X), **and** no sub-tree that lists T in its `blocks` is
  touched(X) but not full(X). (Requires/blocks naming a sub-tree that does not exist are
  ignored; a sub-tree is never checked against itself unless it lists itself.)

Consequence for vanilla: specialisations need both primary stages complete (2 + 2
talents); after a talent is taken in one specialisation, the other two are locked until
the first one is full (all four stages at their maximum of 1), then they open again — so
over a long campaign every specialisation can be completed, one at a time.

## 4. Viability of one talent (`IsViableTalentForCharacter(C, t, X)`)

X is the current selection (or the unlocked set). In order:

1. C has no info or no job → **not viable**.
2. total talent points − |X| ≤ 0 → **not viable** (this applies to already-unlocked
   talents too).
3. The job has no tree → not viable.
4. t is **locked** for C: C's saved stat `LockedTalents` for identifier t (matching
   rules `05` §2.2) ≥ 1 → not viable. (No info → treated as locked.)
5. t is already unlocked **and** in the job's tree → **viable** (keeps talents valid after
   content changes moved them).
6. For each sub-tree in file order:
   a. t in this sub-tree and the sub-tree is full(X) → **not viable** (stop);
   b. for each stage in order: if t is in the stage → result = (stage not full(X)) and
      requirements met(this sub-tree, X) (stop); otherwise, if the stage is not
      complete(X) → leave this sub-tree (later stages are unreachable).
7. Not found reachable → not viable.

## 5. Selection check (`CheckTalentSelection(C, S)`)

Returns the subset of S that can be unlocked together, in the order they were accepted:

```
accepted := []
repeat
  progress := false
  for t in S (in S's own order):
    if t ∉ accepted and viable(C, t, accepted): append t; progress := true
until not progress or S is empty
```

Because viability is tested against the growing `accepted` list, a talent in stage 2 is
accepted only after enough stage-1 talents were, regardless of the order in S, and the
point budget (step 4.2) caps the result at total points. Used by the menu after every
change (`06-ui.md` §2) and when applying (§7.2).

## 6. Stage state (menu colouring)

`StageState(C, sub-tree id, stage index i, S)`:

1. No info/job, no tree for the job, or no sub-tree with that identifier → **Invalid**.
2. Stage i complete for the info (U) → **Unlocked**.
3. Requirements not met(sub-tree, S) → **Locked**.
4. Stage i touched(S) → **Highlighted**.
5. If i > 0: previous stage not complete(S) → **Locked**; remember whether the previous
   stage is complete for the info.
6. total points − |S| > 0 → **Highlighted** if the previous stage is complete for the
   info (or i = 0), else **Available**.
7. Otherwise **Locked**.

Talent (icon) state, per talent t: base = Locked if not viable(C, t, S) or already
unlocked, else Available; then Unlocked if unlocked; else Highlighted if t ∈ S.
Showcase icon state: Locked if every member's state is Locked, else Available; then the
first member found Highlighted or Unlocked (in the showcase's set order) decides.
Colours and styles: `tab-menu.md` §8.3.

## 7. Giving a talent

### 7.1 `GiveTalent(prefab, addingFirstTime)`

1. No info → false.
2. Add the identifier to U (no duplicate).
3. The character already has an instance of this prefab → **false** (nothing else).
4. Server: an "update talents" entity event.
5. Build the instance (`03-abilities.md` §1), append it to the character's instance list,
   activate it with `addingFirstTime` (`03-abilities.md` §2.3), set its "added this round"
   flag := `addingFirstTime`.
6. If `addingFirstTime`: client unlock message (`06-ui.md` §6.1); analytics (not
   reproduced).
7. True.

By identifier: no prefab with that identifier → warning ("talent does not exist") and
false, **U unchanged**.

### 7.2 Callers

| Caller | addingFirstTime |
|---|---|
| Talent menu Apply: every talent of the selection check, in order (`06-ui.md` §3) | true |
| Reset re-adding kept extra talents (`01` §6.1 step 6) | true |
| `<GiveTalentInfo>` status effect (`status-effects.md` §11.6) | true |
| `CharacterAbilityUnlockApprenticeshipTalentTree` (§10) | true |
| Console `givetalent`, `unlocktalents` (`06-ui.md` §7) | true |
| Spawn: `LoadTalents` (§9.2) | **false** |
| Multiplayer client: server's "update talents" (per talent's "added this round") | as sent |

### 7.3 Queries

- **has talent** t: t ∈ U (no info → false). Note: U, not the instance list.
- **all talents unlocked**: the job has no tree → true; else for every stage of every
  sub-tree: if full(U) → fine; else with k = the number of the stage's talents that are not
  locked (§4 step 4), the stage needs |stage ∩ U| ≥ min(max, k). True only if every stage
  passes.
- **talent dot** (`tab-menu.md` §2.4): controlled character with info, available points
  > 0 and not all talents unlocked.

## 8. Extra talents

Talents in U outside the job's tree:

- come from `<GiveTalentInfo>` (endocrine booster: a random one of a list, never one in
  the user's tree), the apprenticeship graduation (§10), console commands, NPC data;
- cost no points; shown in the stat panel's "extra talents" list unless
  `ishiddenextratalent` (`tab-menu.md` §8.2);
- survive a reset unless their identifier is in the **resettable** set (§10 adds to it);
- the resettable set is saved per talent (`resettable="true"`, `save-format.md` §5.9.3).

## 9. Load and spawn

### 9.1 Info load (save or character element)

Order inside the character element matters (children in document order;
`save-format.md` §5.9.3 owns the attribute details):

1. `savedstatvalues` fill the saved stats.
2. `Talents`: saved version = its `version` attribute (default: the running game's
   version, so no migration runs). For each `talent` child (name compared
   case-insensitively; empty identifier skipped): if a prefab exists, run each of its
   migrations whose version is **greater** than the saved version (.NET `Version`
   ordering: compare major, minor, build, revision; a missing component counts as lower
   than 0); then add the identifier to U — **also when no prefab exists** (unknown talents
   stay in U until the next spawn); `resettable="true"` → add to the resettable set.

Migrations need the saved stats to be loaded first: a `Talents` element placed before
`savedstatvalues` would migrate nothing (the writer always puts saved stats first).
Migration order within one talent: unspecified set order in the original; vanilla
migrations of one talent touch different identifiers, so Abyssal uses file order.

### 9.2 Spawn (`LoadTalents`)

Every time a body is spawned for an info (campaign round start after inventory and health,
`round-flow.md` §5.3 step 4 / `character-info.md` §10.4; scripted spawns of NPCs with
talents; respawns in multiplayer; console spawns):

1. For each t in U (set order): GiveTalent(t, addingFirstTime = false).
2. Every t for which that returned false is removed from U afterwards, with the warning
   "had talent that did not exist". This includes unknown talents (intended) **and**
   talents that already had an instance on this character (only if spawn ran twice on the
   same body — never in single player; reproduce, do not guard).

So a save with a talent from a removed mod loses it at the next round start, and the next
save no longer lists it.

### 9.3 What "addingFirstTime = false" means

Abilities that act once per unlock check the flag: permanent stats given on unlock,
additional talent points, item stats to tagged items, submarine upgrades, the
apprenticeship tree unlock. Abilities that build character state ignore it: stats, flags,
resistances, temporary stat modifiers, campaign metadata. Details per ability in
`04-catalogue.md`; groups whose activation conditions fail at spawn do not activate
(`03-abilities.md` §2.3).

## 10. Apprenticeship (assistant)

- Stage 1 of `apprentice` is a showcase (`apprenticeship`) holding
  `apprenticeship_captain`, `_doctor`, `_security`, `_mechanic`, `_engineer`; the stage
  allows one. Each gives a saved stat `Apprenticeship` with identifier = the job identifier
  (value 1, on unlock) and a skill bonus.
- **Apprentice job** of C: the first job prefab for which C's saved stat `Apprenticeship`
  with that job's identifier is > 0; none → no job. "First" follows a hash set of the job
  prefabs in the original (no defined order); it matters only with two apprenticeship
  stats, which vanilla cannot produce (the stage allows one, a reset clears saved stats).
  Abyssal: job prefab collection order.
- `graduationceremony` runs `CharacterAbilityUnlockApprenticeshipTalentTree` once (guarded
  by its own saved stat): authority only, needs an apprentice job with a tree. For each
  **specialisation** sub-tree of that job's tree (file order) it builds a set: every stage
  talent that is not a showcase member and not locked for C, plus, for every showcase of a
  stage whose members are not all locked, **one random member** (unsynced; quirk: drawn
  from all members, locked ones included). One of those sets is chosen at random
  (unsynced; set order of the original is hash-based, Abyssal uses sub-tree order before
  drawing). Every talent of the chosen set that C does not have is given (first time) and
  added to the resettable set. Vanilla apprentice jobs have no showcases, so the sets are
  the specialisation's talents (both options of two-option stages included).

## 11. Set ordering (save byte parity)

U and the resettable set are .NET 8 hash sets. Their iteration order (used for saving,
`LoadTalents`, the reset's kept list and the menu's initial selection) is insertion order,
except that an identifier added after a removal takes the **most recently freed** slot.
Removals happen in §9.2 step 2 and in nothing else that single player reaches (a reset
clears the whole set, which restarts insertion order). Abyssal stores U as an ordered list
with that slot-reuse rule. The menu selection S is a separate set with the same rules
(`06-ui.md` §2).

UNVERIFIED U1: reference commit 0ff1b79 equals the shipped 1.15.40.0 assembly for the files
listed in Sources (check: decompile only the method list/IL size of `TalentTree`,
`CharacterTalent`, `CharacterAbilityGroup*` from the install's `Barotrauma.dll` and compare
with the reference build; allowed as interoperability information, `AGENTS.md` §2.1).

## Edge cases

- A tree listing a talent with no prefab: no slot in the menu (`tab-menu.md` §8.3), but
  the talent still counts in stage sizes and predicates (it can never be selected, so a
  stage needing it may be impossible).
- A talent in two sub-trees: viability uses the first sub-tree that contains it.
- Changing a job is not possible in single player; a mismatch (U from another job's tree)
  makes those talents "extra": free, kept by resets.
- Talents can be selected and applied mid-round; abilities start working immediately.

## Test plan

1. Predicates and viability on the fixture: every branch of §4 (incl. step 5 with a talent
   moved out of its stage, step 6a, and the `break` of 6b).
2. Selection check: S given in reverse stage order is accepted fully; with total points 3
   and 4 candidates, only 3 are accepted.
3. Stage states for: no job, unlocked, blocked specialisation, highlighted with selection,
   previous stage incomplete, available vs highlighted (previous complete for the info),
   no points.
4. Load: migrations run only for older versions; unknown talent kept in U then removed on
   spawn; resettable flag; `Talents` before `savedstatvalues` migrates nothing.
5. Ordering: remove one talent then add another → it takes the freed position; saved
   order matches.
6. Apprenticeship: apprentice job lookup with two apprenticeship stats (first job in
   collection order wins); graduation picks one specialisation set; talents marked
   resettable; second activation guarded.
