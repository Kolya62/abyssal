# CPR, grabbing and dragging characters (behaviour spec)

Status: spec for implementation. Game version 1.15.40.0.

Scope: the **selected character** relation (one character holding another: dragging,
treating, searching), who may grab whom, when the hold breaks, the humanoid drag pose and
forces, movement limits while dragging, putting a dragged character into a controller item, and
**CPR**: starting and stopping, the per-tick pose, oxygen stabilisation, pumps, insufficient-skill
damage, the revive roll with exact tick counts, skill gain, network fields, plus worked
examples on Humpback.

Not here (linked): pose details shared with other animations (`animation.md` §5, §6, §11, §12.2
`Grab`, §14 summary, §16.8 non-humanoid dragging and eating), pull joints and ragdoll state
(`ragdoll.md` §3.2, §9.2), the health model and the CPR health numbers (`character-health.md`
§9–§11.3, `afflictions.md` §9), input sampling and focus (`interaction.md` §2, §4, §5, §12),
controller put-in (`interaction.md` §9.2), the health window and its CPR button drawing
(`character-hud.md`), treatment (`medical-treatment.md`), AI rescue behaviour (AI spec), skill
gain amounts (character info / skills spec).

Prefixes: `S/` = `Barotrauma/BarotraumaShared/SharedSource`, `C/` =
`Barotrauma/BarotraumaClient/ClientSource`, `V/` = `Barotrauma/BarotraumaServer/ServerSource`.

## Sources

- `S/Characters/Character.cs` (selected character property and bookkeeping, `SelectCharacter`,
  `DeselectCharacter`, `CanBeSelected`, `IsDraggable`, `CanBeDraggedBy`, `CanBeHealedBy`,
  `CanRunWhileDragging`, `LockHands`, stun and death paths, the 200 px check in `Control`,
  the Grab/Health input branch, `GetDistanceToClosestLimb`, knocked-down predicates)
- `S/Characters/Animation/HumanoidAnimController.cs` (`DragCharacter`, `UpdateCPR`,
  `BreakFromGrabDistance`, CPR timers, last revive time)
- `S/Characters/Animation/AnimController.cs` (animation state switches that end CPR)
- `S/Characters/Animation/Ragdoll.cs` (only: hand severing deselects; pull joints kept while
  dragged)
- `S/Characters/Params/Ragdoll/RagdollParams.cs` (only: `draggable`)
- `S/Characters/Health/CPRSettings` (in `S/Characters/Health/Afflictions/AfflictionPrefab.cs`)
- `S/Characters/SkillSettings.cs` (only: `SkillIncreasePerCprRevive`)
- `C/Characters/Health/CharacterHealth.cs` (only: CPR button visibility and click)
- `C/Characters/CharacterNetworking.cs`, `V/Characters/CharacterNetworking.cs` (CPR bit,
  selected character in state messages)
- `C/Characters/Animation/Ragdoll.cs` (only: applying the server's CPR state)
- `S/Items/Components/Machines/Controller.cs` (only: put-in and forced deselection)
- `S/Characters/AI/Objectives/AIObjectiveRescue.cs`, `S/Characters/AI/HumanAIController.cs`
  (only as callers)
- Install: `Content/Afflictions.xml` (`<CPRSettings>`), `Content/SkillSettings.xml`,
  `Content/Items/Fabricators/fabricators.xml` (`deconstructor`),
  `Content/Items/Weapons/depthcharge.xml` (`boardingpod`), `Content/Items/Jobgear/Clown/clown.xml`
  (`clowncrate`)

---

## 1. Terms and predicates

- **Selected character** of C (`C.selected`): the character C holds; **selected-by** of T: one
  character holding T (bookkeeping, §2.3). At most one selected character per holder; several
  holders may select the same T.
- Character predicates (from `character-health.md` and the character spec):
  - *unconscious*: health says so (vitality ≤ 0 etc.);
  - *incapacitated* = unconscious or paralysed;
  - *knocked down* = stun timer > 1 s **or** incapacitated (a short stun ≤ 1 s does not count);
  - *knocked down or ragdolled* = (ragdolled and not hanging on a rope) or knocked down;
  - *allow input* = not removed, not incapacitated, stun ≤ 0;
  - *can interact* = allow input and the species can interact and not both hands disabled;
  - *both hands disabled* = hands locked (handcuffs, §2.4) or all hands lost.
- `IsDraggable(T)` = not removed **or** the ragdoll param `draggable` (default true). For a live
  character this is always true (quirk kept from the original).
- `CanBeDraggedBy(T, C)`: T draggable; C present and has a hand left; then
  - T is a pet and C is on a friendly team with it → true unless T's enemy AI is in an
    aggressive state;
  - else true iff T is knocked down or ragdolled, **or** T's hands are locked, **or** T is a bot
    on C's team, **or** T is a bot that grants friendly access to C's (friendly) team.
- `CanBeHealedBy(T, C)` (treatment selection): C not climbing, C can interact, C has a hand; T
  uses a health window that is not disabled; T is friendly to C **or** draggable by C; C can
  interact with T within 160 px (no visibility check, `interaction.md` §3.6).
- `CanRunWhileDragging(C)`: no selected character or it is not draggable → true; the selected
  character neither incapacitated nor stunned (stun ≤ 0) → **false**; else true iff C has the
  ability flag `MoveNormallyWhileDragging` or "allow running while encumbered". Running needs
  this to be true (plus the usual run conditions).

## 2. Selecting and holding

### 2.1 Input (interaction update, `interaction.md` §5 step 5)

In this order, first match:
1. C holds someone and **Grab** or **Health** was hit → release (§2.2).
2. A focused character F, **Grab** hit, `CanBeDraggedBy(F, C)`, and (C can interact, or F is
   dead and C can eat — non-humanoid eaters) → select F (drag).
3. F not incapacitated, **Use** hit, F is a pet, C can interact → pet play (AI hook).
4. F present, **Health** hit, `CanBeHealedBy(F, C)`: if F is C's selected character → release
   and **[client]** close the health window; else select F, **[client]** start the treatment
   cooldown and open F's health window; **[server]** notify clients (health window hook).

So "treating" and "dragging" are the same relation: a character opened in the health window is
also held and pulled (§3). The server runs the same branch for remote players from their input
message (`interaction.md` §2.3).

### 2.2 Select / release

- `select(C, T)`: T none or T = C → nothing; else C.selected := T (§2.3).
- `release(C)`: nothing held → nothing; if the held character does not allow input, reset its
  pull joints (a conscious character's joints are left alone); C.selected := none.

### 2.3 Bookkeeping of the relation

Setting C.selected to a new value (a no-op if unchanged):
1. If C held someone (old T): T.selectedBy := none, then the first **other** character (character
   list order) that still holds T becomes T.selectedBy.
2. **[client]** HUD texts recreated if C is controlled; C's own health bar hidden while holding
   someone (UI hook); on scaled non-ultrawide HUDs the chat box auto-hides (UI hook).
3. C.selected := new; if not none, new.selectedBy := C.

### 2.4 Everything that releases the hold

| Cause | Where |
|---|---|
| Grab or Health hit while holding (§2.1) | input |
| Held character removed or out of reach (§2.5) | `Control`, every tick |
| Holder has no hands (both hand limbs missing) | drag step, every tick (§3) |
| Climbing with a conscious target (authority) | drag step (§3.2) |
| Line of sight blocked between a pulling hand and its target limb (authority) | drag step (§3.3) |
| Target breaks free (authority): distance > 1.4 m, target allows input and moves away | drag step (§3.3) |
| Holder's hands locked (setting "lock hands" true) | `LockHands` setter |
| Holder stunned (stun set > 0) | stun setter |
| Holder ragdolls, dies or becomes incapacitated (the "cannot act" path clears it directly, without resetting the target's joints) | `Control` / health update |
| A severing on the holder leaves **any one** hand limb (left or right) cut off from its main limb; the item in that hand slot is dropped too. The check covers every disconnected limb, also a hand severed earlier, so once the holder has lost a hand **every** later severing of any of its joints releases again | ragdoll severing (`ragdoll.md` §9.5 step 4) |
| Holder uses a controller item itself, or a controller pulls a held character inside | `Controller` select (`interaction.md` §9.2) |
| A held character becomes attached to a controller (teleport finished) → its holder lets go | `Controller` update |
| Held character removed: every holder's selection cleared | character removal |

"Lock hands" is a counter, see §2.6.

### 2.5 Reach check (each tick, `Control`)

If C holds T and (T cannot be selected — T removed — **or** (squared distance between T's and
C's world positions > 200² **and** T's distance to its closest limb from C's position (moved into
T's coordinate space) > 2 m)) → release. Closest-limb distance = min over non-severed limbs of
(|point − limb position| − the limb body's max extent), early 0. So a long creature held by one
end stays held while any of its limbs is within 2 m.

### 2.6 Locked hands (handcuffs)

State: a counter in [0, 10], 0 at spawn; the hands are **locked** while it is > 0. The property
`LockHands` reads that and writes per call, not per second: true adds 1 and releases whoever the
character holds (§2.4); false subtracts 0.5.

- Vanilla `handcuffs` (tag `handlocker`, worn in both hand slots at once) write true every tick
  through an `OnWearing` effect on the character, so the hands lock on the first tick.
- At the end of the character's control step a living character writes false. That step is not
  reached while it is stunned, incapacitated, ragdolled or disabled: the counter then keeps its
  value. Net +0.5 per tick while cuffed; after removal a full counter needs 20 ticks to unlock.

While locked:

| Effect | Rule |
|---|---|
| "Both hands disabled" (also true when both hands are lost) | cannot interact with items or characters, use ladders, treat, open doors (bots), equip or unequip (bots); the selected item is deselected |
| Pose | hands behind the back, `animation.md` §5 step 9 |
| Being dragged | anyone with a hand left can drag the character, conscious or not |
| Own inventory | locked in the HUD, tooltip `handcuffed` (lost hands: `inventorylocked.handslost`): the wearer cannot take the cuffs off |
| Inventory seen by others | accessible as if knocked down, so another character can remove the cuffs |
| Controllers that force the user to stay | a locked user is not checked for still selecting the item, like a stunned one |
| Bots | arrested enemies are no targets for auto-operated turrets; a cuffed bot does not break free of dragging; in combat it retreats |
| Death | held items are not dropped, so the cuffs stay on |

"Is handcuffed" (AI targeting, arrests) is a different test: a human with a `handlocker` item
equipped, whatever the counter says. Moving, running and jumping are not limited.

Getting rid of the cuffs: only somebody else can take them off (or a prisoner bot by its escape
objective, `ai-objectives.md` §16). There is no struggle action and guards never release anybody.
NPCs do not react to a theft of `handcuffs` that the taker wears.

Status (2026-12-22): `Ragdoll::lock_hands`, tests in `dragging_install.rs`. Not done: the turret,
"does not break free" and death rows (those behaviours do not exist yet).

## 3. Humanoid drag step (every tick while holding, before the animation switch)

Runs in the holder's humanoid controller update whenever C.selected is set — also during
treatment and **during CPR** (CPR runs afterwards and overrides the hands, §4.2).
Non-humanoid holders: `animation.md` §16.8.

### 3.1 Common part

1. Own torso, left and right hand limbs. No hand at all → release, stop.
2. Target grab limbs: left = target's LeftForearm, else its torso, else its main limb; right =
   RightForearm, else torso, else main limb.
3. Target does not allow input → reset the target's pull joints (every tick).
4. *Pose controlled* = the target's selected or secondary-selected item has a `Controller` with
   `ControlCharacterPose` (e.g. a target sitting at a periscope).

### 3.2 While the holder is climbing

1. Target allows input and this is not a multiplayer client → release, stop (conscious people
   cannot be dragged up ladders).
2. Target torso (else main limb). If the target faces another way → flip it.
3. Anchor point = own torso position, converted into the target's submarine space when the two
   are in different spaces (sub ↔ outside, sub ↔ another sub).
4. Target torso: pull joint on, anchor = point + (−facing × 0.2 m, 0), max force 5000.
5. Each non-severed target grab limb: pull joint on, anchor = point + (facing, 1) × 0.2 m, max
   force 5000.
6. **[multiplayer client]** reset the holder's collider dynamics. Target ignores platforms.

### 3.3 On foot or swimming

1. Hands: in water only one hand is disabled (left if present, else right); on land both.
2. For i = 0 (left) and 1 (right):
   1. Target limb: i = 0: the left grab limb if not severed, else the right one if not severed,
      else the target torso; i = 1: mirrored.
   2. Pulling hand = own left (i = 0) / right (i = 1); missing → next i.
   3. **[authority]** visibility ray (ignoring subs) from the pulling hand to the target limb
      (positions converted into a common space). A blocking body that is not an item with an
      enabled selective collider → release, stop.
   4. In water only i = 0 pulls (i = 1 skips the rest).
   5. `diff` = target limb world position − hand world position (metres).
   6. Hand pull joint on. If the target limb is the torso or the target's main limb:
      - hand max force 5000; if the holder cannot run while dragging: TargetMovement ×=
        clamp(own mass / target mass, 0.5, 1);
      - shoulder = the right shoulder joint's anchor A (world, sim); target limb position in the
        holder's space; `dist` = |target − shoulder|; dir = (target − shoulder)/dist (invalid →
        (0, −1)); on land dir := lerp(dir, (0, −1), 0.5) (not renormalised);
      - arm = upper arm length + forearm length; hand anchor = shoulder + dir × min(dist,
        2·arm); target anchor = shoulder + dir × arm (converted to the target's space if in a
        different sub); target force 200;
      - if the hand anchor would move more than 50 m from the joint's anchor A → analytics
        warning, anchor not changed.
      Else (a forearm): hand anchor = hand + diff, max force 5000; target anchor = target limb
      − diff; target force 5000.
   7. Unless pose controlled: target limb pull joint on with that force and anchor; target limb
      disabled; target's `movement` := −diff.
3. `d` = distance between the two characters' world positions (m).
4. **[authority]** if d > **1.4 m**, the target allows input and (target − holder) · target's
   TargetMovement > 0 → release, stop (breaking free).
5. If the holder cannot run while dragging and (target − holder) · own TargetMovement < 0
   (moving away): own TargetMovement ×= clamp(1.5 − d, 0, 1).
6. Target does not allow input → it copies the holder's stairs, ignore-platforms flag and
   TargetMovement. Else if the target is an AI character, not controlled locally and not pose
   controlled: if it faces toward the holder side mismatch (its facing > 0 equals "holder is to
   the right") → lock its flipping for 0.5 s; else TargetDir := toward the holder; its
   TargetMovement := (holder position + (0.5 m × sign(target x − holder x), 0)) − target
   position, or zero when shorter than 0.1 m (the bot steps to 0.5 m beside the holder).

Pull joints stay active on an unconscious, dragged ragdoll (the ragdoll does not reset them while
it is draggable and held, `ragdoll.md` §9.2).

## 4. CPR

### 4.1 Starting and stopping

- **Player**: the CPR button of the health window (`character-hud.md`) is visible when the
  window's character is the controlled character's selected character, is not dead, is knocked
  down, and this health window is the open one; it shows selected while the controlled
  character's animation is CPR. Click: refused if the controlled character holds nobody, or the
  held character is neither unconscious nor stunned; else toggle the controlled character's
  animation between CPR and none, reset the held character's pull joints, and **[multiplayer
  client]** send the character "treatment" event (§5).
- **Server**: on that event from the client controlling the character, set the animation to CPR
  or none as the bit says (no further check; §4.2 step 1 stops it if invalid).
- **AI** (rescue objective): selects the patient and sets the CPR animation (AI spec).
- **Ends** when: the per-tick check fails (§4.2 step 1); the holder releases the target (§2.4);
  the button is clicked again; any animation change replaces it — starting to use an item or to
  climb sets the animation to using/climbing (`animation.md` §3.2).
- While the animation is CPR the humanoid update runs the drag step (§3) and then CPR instead
  of walking/swimming (movement input ignored); the player's cursor-facing logic is skipped;
  CPR timers reset to 0 on every tick the animation is not CPR.

### 4.2 Per tick (holder H, target T, humanoid holders only)

1. H holds nobody, or T is conscious **and** alive **and** stun ≤ 0 → animation := none, stop.
   (A dead target does not stop CPR.)
2. Crouching on. `offset` = (−H facing × 0.75 m, 0); TargetMovement := ((T position + offset −
   H position).x, 0), x zeroed when |x| < 0.1 m.
3. T has no torso → animation := none, stop.
4. Facing: toward T's head (T's position if no head). On the first CPR tick only (anim timer ≤
   0), if T faces the same way as H's target direction → flip T once.
5. T (humanoid) falls prone with strength 1, hands and torso not moved (`animation.md` §11).
6. H's head and torso limbs disabled; standing pose (`animation.md` §6); both hands grab T's
   torso + (0, 0.2 m) (`animation.md` §12.2 `Grab`).
7. `prevVitality` = T's vitality; *was critical* = prevVitality < 0. `boost` = H's `CPRBoost`
   stat; `skill` = H's `medical` skill level; *oxygen ok* = T's oxygen available ≥ 30.
8. **[authority]** only if *oxygen ok* (all three sub-steps are inside this condition; without
   oxygen nothing here runs, not even the boost floor):
   1. T.oxygen += 0.5 × dt;
   2. if boost ≥ 1: T.oxygen := max(T.oxygen, −10);
   3. then, if T.oxygen < −10 (read after sub-steps 1–2): T.oxygen += clamp(skill ×
      stabilizationperskill, stabilizationmin, stabilizationmax) × dt.
9. Head pull joint → T's head + (0, 0.8 m) (if both heads exist); torso pull joint → (own torso
   x, collider bottom + torso height − 0.1 m).
10. **Pump** when the pump timer ≥ 1 (f32 accumulator):
    1. impulse (0, −20) on H's torso and on T's torso, each capped at 64 m/s (the network max
       body velocity); T's impact damage disabled for 0.15 s; pump timer := 0;
    2. if skill < `damageskillthreshold`: T's last damage source := none; T takes
       `insufficientskillaffliction` of strength (threshold − skill) × `damageskillmultiplier`
       (source H) on its torso through the limb damage routine, at the torso position, stun 0,
       with sound, zero impulse, **no attacker** (`character-health.md` §5);
    3. **[authority]** if oxygen ok and the anim timer > 2.0: chance = clamp((skill ×
       `revivechanceperskill`)^`revivechanceexponent`, min, max) × (1 + boost); one draw
       `Range(0, 1)` from the **synced** (server-and-client) stream; draw ≤ chance → T.oxygen :=
       max(T.oxygen + 10, 10) (+ success hook), else failure hook (scripting).
11. Pump timer += dt; anim timer += dt.
12. If T is alive **or** oxygen is not ok: recalculate T's vitality; if *was critical* and the
    new vitality > 0 and the game's total time > H's last revive time + 10 s: H gains
    `SkillIncreasePerCprRevive` (× the current skill-gain multiplier) in `medical`
    (character info spec), achievement hook, last revive time := total time, **[server]** karma
    "health changed" for T by H with damage min(prevVitality − vitality, 0), and T forgives H
    as an attacker (its AI will not retaliate for CPR damage).

Vanilla settings (`Content/Afflictions.xml`): per-skill 0.007, exponent 2, min 0.05, max 0.5;
stabilisation per skill 0.02, min 0.5, max 2; damage threshold 50, multiplier 0.05, affliction
`internaldamage`. `SkillIncreasePerCprRevive` 40 (`Content/SkillSettings.xml`; code default 0.5).

### 4.3 Tick counts (60 Hz, f32 accumulators)

Both timers start at 0 on the first CPR tick and grow by f32(1/60) at the end of every CPR
tick; 60 additions give 0.99999994 < 1, 61 give 1.0166664. So:
- first pump on CPR tick **62**, then every **61** ticks (123, 184, 245, …);
- the anim timer exceeds 2.0 after 121 additions → the first pump that may revive is tick
  **123** (the second pump); every later pump rolls.
Each roll consumes exactly one synced draw (multiplayer parity: `random.md`).

## 5. Network

- **Client → server**, character event "treatment": one bit, "doing CPR" (the controlled
  character's animation is CPR). Accepted only from the client controlling that character.
- **Server → client** character state (per update, `game-loop.md`/networking): a bit "has a
  selection"; if set: selected character id (u16, null id if none), selected item id, selected
  secondary item id, and, only when a character is selected, the "doing CPR" bit. Clients set
  the selection and, through the position-state buffer, the CPR animation (on) or clear it
  (off) for remote characters.
- Clients run the drag and CPR poses locally; the authority-only parts (breaking free, line of
  sight, climbing release, oxygen, revive roll) run on the server or in single player.

## 6. Putting a held character into an item

A controller with `AllowPuttingInOtherCharacters` takes the holder's selected character when
the holder selects the item and the held character can be put inside (knocked down or
ragdolled, or both hands disabled, or a pet; may enter subs; containable): `interaction.md`
§9.2 step 3 (stun ≥ 1 s, the held character becomes the controller's user). Vanilla:
`deconstructor` (in 14 vanilla subs; spawns `unidentifiedbiologicalmaterial`), `boardingpod`,
`clowncrate`. Bunks and beds do not allow it. When the put-in character's teleport into an
attached controller completes, its holder is released (§2.4).

## 7. Order within the tick

| Stage | Work |
|---|---|
| Interaction update (`interaction.md` §15) | Grab/Health selection and release; **[client]** CPR button |
| Character `Control` | 200 px reach check |
| Animation (`TickSet::Animation`, `animation.md` §3) | holder's humanoid update: drag step (§3), then CPR (§4.2) when the animation is CPR |
| Physics | pull joints and the pump impulses act |
| Health | oxygen rates (`character-health.md` §9.3) after CPR's stabilisation of the same tick |

## 8. Constants

| Value | Meaning |
|---|---|
| 200 px | max hold distance (with the 2 m closest-limb fallback) |
| 1.4 m | break-free distance |
| 160 px | Health-key reach |
| 0.75 m, 0.1 m | CPR kneeling offset and dead zone |
| 0.2 m, 0.8 m | CPR hand height above the torso, head pull above the target head |
| 0.1 m | CPR torso height reduction |
| (0, −20), 64 m/s | CPR pump impulse and cap |
| 0.15 s | impact damage lockout per pump |
| 1 s, 2 s | pump period, revive delay (f32: 61 ticks, first roll at tick 123) |
| 0.5 /s, −10, 30 | CPR oxygen gain, floor with boost / stabilisation threshold, oxygen-available threshold |
| 10 s | min time between CPR skill gains (game total time) |
| 5000, 200 | drag pull joint max forces (hands / forearms, torso target) |
| 0.2 m, (facing, 1)·0.2 m | ladder drag anchors |
| 0.5 m, 0.1 m², 0.5 s | bot standing offset, dead zone (squared length 0.01), flip lock |
| clamp(m/M, 0.5, 1), clamp(1.5 − d, 0, 1) | movement scaling while dragging |
| 50 m | sanity limit for the hand anchor |

## 9. Worked examples

### 9.1 Dragging an unconscious crewmate through Humpback

Holder H (human, conscious, no talents) presses Grab with the unconscious T focused: T is
knocked down → `CanBeDraggedBy` true; H can interact → H.selected := T, T.selectedBy := H.
Each tick on land: T's pull joints reset (it allows no input), then: H's hands disabled; left
hand ↔ T's LeftForearm, right ↔ RightForearm; authority LOS from each hand to the forearm (a
door between them would break the hold); hand anchors := hand + diff (force 5000), forearm
anchors := forearm − diff (5000), forearms disabled, T.movement := −diff. T copies H's
TargetMovement, stairs and platform flag, so its legs follow. H cannot run (T incapacitated,
no talent): walking away with d = 1.0 m → TargetMovement × 0.5; at d ≥ 1.5 m → 0, so H cannot
outpace T. Climbing the central ladder: T is unconscious → allowed: T's torso pinned 0.2 m behind
H's torso and its forearms 0.2 m above/in front, force 5000, platforms ignored. If H walks 2 m+
from T (e.g. T stuck on geometry) the 200 px check releases T.

### 9.2 Opening a bot's health window

A conscious bot B on H's team, 1 m away: Health hit → `CanBeHealedBy` (friendly, 100 px ≤ 160)
→ H.selected := B, health window opens. Drag step: B allows input → its joints are not reset;
B's forearms are pulled toward H's hands (unless B sits at a pose-controlling controller); B is
an AI character → its TargetMovement points to 0.5 m beside H, so it walks over. If B moves away
(its own TargetMovement pointing away) while farther than 1.4 m → released.

### 9.3 CPR on an unconscious human in Humpback (vanilla settings)

T: human, unconscious after suffocating, oxygen −40, now lying in a Humpback room whose oxygen
is above 30 % (oxygen available rises back to ≥ 30 at up to 50/s). H holds T and clicks CPR.
- **Skill 30**: stabilisation clamp(0.6, 0.5, 2) = 0.6/s. Per second: +0.5 (CPR) + 0.6
  (oxygen < −10) − 1.0 (unconscious loss, `character-health.md` §9.3) = **+0.1/s**. Pumps on
  ticks 62, 123, 184, …: each deals `internaldamage` (50 − 30) × 0.05 = **1.0** to the torso (1
  vitality). Revive chance (30 × 0.007)² = 0.0441 → clamped to **0.05** per pump from tick
  123; success → oxygen := max(−40 + …, 10 + −40 + …) = **10** → `oxygenlow` 90 → vitality
  loss (90 − 50)/150 × 2 × 100 = 53.3 → vitality 46.7 − pump damage so far > 0 → conscious;
  *was critical* and now > 0 → H gains 40 × multiplier medical skill (if 10 s have passed since
  the last gain), T forgives H.
- **Skill 50**: stabilisation 1.0/s → net +0.5/s; no pump damage (50 is not < 50); chance
  (0.35)² = **0.1225** per pump; expected ≈ 8 pumps (≈ 8 s after the first roll).
- **Skill 75**: chance (0.525)² = 0.2756; **skill ≥ 101.02**: chance capped at 0.5.

## 10. Edge cases and quirks (reproduce)

1. CPR continues on a target that dies during it (only conscious-and-alive-and-unstunned ends
   it); the CPR button is hidden for dead targets.
2. The server accepts the CPR bit without checking the target; the per-tick check corrects it.
3. The drag step runs during treatment and CPR (the held character is pulled by the forearms
   even while the hands grab its torso for CPR).
4. `IsDraggable` is always true for live characters (the ragdoll `draggable=false` only matters
   for removed characters); creature-side refusal comes from `CanBeDraggedBy`.
5. Release by the "cannot act" path (holder ragdolled/incapacitated) does not reset the
   target's pull joints; `release` does (for targets without input).
6. Several holders can hold the same target; the target's selected-by points to one of them.
7. A stun ≤ 1 s does not make a character draggable (knocked down needs > 1 s), but any stun
   allows CPR to start/continue.
8. Line of sight and break-free checks are authority-only; clients may show a hold for a tick
   longer than the server.

## 11. Test plan

Unit tests (hand-written character fixtures with mock health and ragdoll):
1. `CanBeDraggedBy` table: knocked down (stun 1.0 vs 1.01), ragdolled on/off rope, locked hands,
   own-team bot, friendly-access bot, friendly pet aggressive/not, holder without hands.
2. Input branch order (§2.1): Grab/Health while holding releases; Health toggles on the same
   character.
3. Selection bookkeeping with two holders; release resets joints only for input-less targets.
4. Reach check: 200 px and 2 m closest-limb fallback (long creature fixture).
5. Drag step: target limb choice with severed forearms; water single hand; climbing release for
   conscious targets; movement scaling (mass ratio, 1.5 − d); break free at 1.4 m; bot standing
   point.
6. CPR state machine: start conditions, stop conditions, dead target continues, animation
   overwrite by item use.
7. CPR numbers: tick counts 62/123/184 with f32 accumulators; oxygen per tick for skills 30/50
   with and without boost; damage per pump; chance clamps; one synced draw per pump from tick 123
   (seeded stream fixture). Oxygen-starved target (available < 30) with boost ≥ 1 and oxygen
   −50: oxygen unchanged by step 8 (no floor, no stabilisation).
8. Skill-gain gate: was critical → positive, 10 s spacing.
9. Network: CPR bit accepted only from the controlling client; state message layout with and
   without selection.
10. Severing release (§2.4): severing a holder's forearm joint releases; severing the other
    arm's hand alone releases too (one hand left); after one hand is lost, re-selecting and
    severing an unrelated joint (a leg) releases again; the held item in the severed hand drops.
11. Parity scene (`abyssal-parity`): Humpback, an unconscious human at oxygen −40, healer skill
    50, record oxygen and vitality per tick until revival with a fixed synced seed.

## 12. UNVERIFIED (running game only)

None.

## 13. Decisions for the user

None.

## 14. Ledger notes (to apply)

- `Barotrauma/BarotraumaShared/SharedSource/Characters/Animation/HumanoidAnimController.cs` —
  append: "Drag step (limb choice, ladder drag, LOS release, forces, break free, movement
  scaling, bot standing point) and CPR per tick (pose, oxygen, pumps, damage, revive roll,
  skill gain gate, f32 tick counts). (spec: docs/specs/cpr-and-dragging.md §3, §4)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Character.cs` — append: "Selected
  character relation, select/release, draggable/healable predicates, CanRunWhileDragging, lock
  hands, reach check, release causes. (spec: docs/specs/cpr-and-dragging.md §1, §2)"
- `Barotrauma/BarotraumaClient/ClientSource/Characters/Health/CharacterHealth.cs` — append:
  "CPR button visibility and toggle. (spec: docs/specs/cpr-and-dragging.md §4.1)"
- `Barotrauma/BarotraumaClient/ClientSource/Characters/CharacterNetworking.cs`,
  `Barotrauma/BarotraumaServer/ServerSource/Characters/CharacterNetworking.cs` — append: "CPR
  bit (treatment event) and selection fields of the state message. (spec:
  docs/specs/cpr-and-dragging.md §5)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/SkillSettings.cs` — append:
  "SkillIncreasePerCprRevive use. (spec: docs/specs/cpr-and-dragging.md §4.2)"

## Implementation status (Abyssal)

Implemented (2026-12-21) from this spec only:

- `crates/abyssal-sim/src/sim/characters/drag.rs`: the §1 predicates
  (`knocked_down`, `can_be_dragged_by`, `can_be_healed_by`, `can_run_while_dragging`,
  `is_draggable`), the relation with its bookkeeping (§2.2, §2.3: `select`, `release` with the
  joint reset of input-less targets, `clear` for the "cannot act" path,
  `release_holders_of`), the reach check (§2.5, run at the start of the interaction stage's
  after-characters pass), the humanoid drag step (§3.1–§3.3: limb choice, ladder drag, authority
  sight checks precomputed before the controllers pass, forces 5000/200, mass and distance
  scaling, break free at 1.4 m, the copied movement of input-less targets, the bot standing
  point and flip lock), and the non-humanoid step of `animation.md` §16.8 (mass ratio, mouth sight
  check, eating pulls, impulses and jaw torque; on dead targets the two gate draws with cosmetic
  hits that never change health (`CharacterHealth::cosmetic_hit`, reported as
  `HealthEvent::CosmeticHit` for the client), the bite boundary, and at a bite a direct joint
  break (`sever::break_joint`) or, with nothing severable, removal).
- The severing release (§2.4): `sever::after_break` releases the hold and drops the hand slot's
  item whenever any hand limb is cut off from the main limb, hands lost earlier included (the
  quirk); the drag step's "no hand left" check stays.
- `crates/abyssal-sim/src/sim/characters/cpr.rs`: §4.1 (button rule `Simulation::toggle_cpr`,
  `set_cpr` for server/AI, `doing_cpr`), §4.2 per-tick pose and pumps in the holder's controller,
  and the health side (oxygen, pump damage, the revive roll on `SyncedRng`, skill gain with the
  10 s gate) right after the controllers pass, in holder order. f32 timers give the §4.3 tick
  counts (unit test).
- Wiring: the controllers pass lends the held character to its holder
  (`characters/mod.rs::controllers`); held ragdolls keep their pull joints (`Ragdoll::dragged`,
  `animation.md` §5 steps 6 and 9); `CanRunWhileDragging` feeds the control step through
  `Animator::run_while_dragging`; the interaction update (§2.1) uses the predicates; removing a
  character releases its holders.
- Client: the health window's CPR button toggles CPR and shows its state.
- Tests: `crates/abyssal-sim/tests/dragging.rs` (predicate table, Grab key, two holders, reach
  check, forces, speed limit, ladder release, CPR start/stop, pump on tick 62 and 123 with the low
  skill damage, skill 50 oxygen, dead target, test 10 severing release, `animation.md` test 13
  eating and the bite boundary), unit tests in `cpr.rs`/`drag.rs`; ignored
  `dragging_install.rs` (Humpback).

Not yet (hooks):

- §5 network fields and the treatment event (no networking yet).
- §6: done 2026-12-22 (`interaction/controller.rs` `put_inside`, `spawn_check`; test
  `the_helpless_are_put_into_machines`). A deconstructor does not yet harm whom it holds
  (`fabricators.md` §4.9: the linked character); when it is through, it lets them go.
- Lock hands / handcuffs, pets, the friendly-access bot rule, ropes.
- AI rescue (CPR by bots), karma, achievements, "forgive the attacker", scripting hooks.
- Eating: `OnEating` effects, `healthregenerationwheneating`, dropping the eaten character's
  inventory, the pet hook.

Interpretation notes:

- §4.2 step 8: the boost floor and the stabilisation are applied only when "oxygen ok".
  **Confirmed from the reference (2026-12-21)**; the spec now spells this out. No code change.
- `animation.md` §16.8 eating on a dead target: settled 2026-12-21 and implemented as specced
  (no health writes; draw order A, [A's hit], B, [B's hit], [sever]). Client particles and the
  blood decal are hooks fed by `HealthEvent::CosmeticHit` (no blood decals or damage particles
  exist yet).
