# Character rendering (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes how the original
client draws characters (humans and monsters) in the world: which sprite each limb uses,
where and how it is placed, its depth and colour, deformable sprites, the human head and
its attachments, wearables as hooks, limb lights, the passes that draw characters,
culling and interpolation. Written in our own words; no code or shader code copied.
Facts marked "derived" follow from reading the code but have not been compared on screen.

Path abbreviations: `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`S/` = `Barotrauma/BarotraumaShared/SharedSource/`, `SH/` = `Barotrauma/BarotraumaClient/Shaders/`,
`L/` = `Libraries/`. Install paths are relative to the game folder.

## Sources

- `C/Characters/Limb.cs` (limb sprite loading and texture paths, colour, hiding, draw call
  order, wearable draw parameters, alpha clip, flip of origins, limb lights, decorative
  sprite states, joint-bend inputs)
- `C/Characters/Animation/Ragdoll.cs` (per-character depth layer, limb draw order, depth
  offset on ladders and controllers, deformation update)
- `C/Characters/Character.cs` (visibility check, draw entry, front overlays)
- `C/Screens/GameScreen.cs` (character passes inside the main scene)
- `C/Map/Lights/LightManager.cs` (limb light map, character silhouettes in the light map,
  highlight map)
- `C/Physics/PhysicsBody.cs`, `S/Physics/PhysicsBody.cs` (body sprite draw, deformable draw,
  draw position interpolation, collider outline in simple physics)
- `C/Sprite/Sprite.cs`, `S/Sprite/Sprite.cs` (sprite element, origin, depth clamp)
- `C/Sprite/DeformableSprite.cs`, `S/Sprite/DeformableSprite.cs` (mesh grid, transform,
  mirrored UVs, immediate draw)
- `C/Sprite/DeformAnimations/SpriteDeformation.cs`, `Inflate.cs`, `CustomDeformation.cs`,
  `NoiseDeformation.cs`, `JointBendDeformation.cs`, `PositionalDeformation.cs`
- `C/Sprite/ConditionalSprite.cs`, `S/Sprite/ConditionalSprite.cs`, `C/Sprite/DecorativeSprite.cs`
- `S/Characters/Limb.cs` (hidden flags, alpha, `Dir`, scale), `S/Characters/Animation/Ragdoll.cs`
  (when the draw order is rebuilt)
- `S/Characters/Params/Ragdoll/RagdollParams.cs` (sprite params, deformation type names)
- `S/Characters/CharacterInfo.cs`, `C/Characters/CharacterInfo.cs` (head presets, `[VAR]`
  replacement, sprite tags, attachment lists and random picks, colours, head sheet cell)
- `S/Characters/Character.cs` (head attachments attached to the head limb)
- `S/Items/Components/Wearable.cs` (wearable sprite attributes)
- `C/Items/Item.cs` (held item depth, hook only)
- `S/ProcGen/PerlinNoise.cs` (noise map used by noise deformations)
- `L/BarotraumaLibs/BarotraumaCore/Utils/MathUtils.cs` (array resize, inverse lerp)
- `L/MonoGame.Framework/Src/MonoGame.Framework/Graphics/SpriteBatch.cs`, `SpriteBatcher.cs`
  (deferred batches are drawn at `End`; per-item effect parameters applied then, slot 0
  rebound to the item texture), `Effect/EffectPass.cs`, `Shader/Shader.cs`,
  `SamplerStateCollection.cs`, `States/SamplerState.cs` (sampler slots, default
  linear-wrap, shader-declared sampler states)
- `C/Utils/EffectLoader.cs` (`_opengl` shader variants on Linux/macOS), `S/Utils/SafeIO.cs`
  (unsorted directory listing), `C/Map/Levels/LevelObjects/LevelObject.cs` (only pusher of
  positional deformations), `Barotrauma/BarotraumaServer/ServerSource/Characters/CharacterInfo.cs`
  (head indices sent to clients), callers of the character info constructor (stream choice)
- `L/Farseer Physics Engine 3.5/Dynamics/Joints/RevoluteJoint.cs` (joint angle)
- Shaders: `SH/deformshader.fx`, `SH/thresholdtint.fx`, `SH/wearableclip.fx`, `SH/solidcolor.fx`
- Install (read only): `Content/Effects/thresholdtint_opengl.xnb`,
  `Content/Effects/deformshader_opengl.xnb` (sampler tables: slots and "no sampler state"
  flags, read as data), `Content/Characters/Human/Human.xml`,
  `Content/Characters/Human/Ragdolls/HumanDefaultRagdoll.xml`, the textures under
  `Content/Characters/Human/` (sizes measured), and all `Content/Characters/**` ragdolls
  (counts of deformation types and subdivisions).

Related specs: `world-rendering.md` §1.1–1.4, §3.2, §4.5, §9; `map-entity-prefabs.md` §2,
§4.7, §5.1; `ragdoll.md` §3.4, §4, §7.3, §11; `animation.md` §15, §16.6; `character-params.md`
§3.3, §6; `afflictions.md` §6.2–6.3; `random.md` §3.5.

---

## 1. Conventions

- World units are display pixels; 100 px = 1 sim metre (`physics.md`). World Y is up;
  sprites are submitted at `(x, −y)` and the camera flips back (`world-rendering.md` §1.1).
- Sprite batch rules, blend states, colour truncation and clamping are those of
  `world-rendering.md` §1.2–1.3 and `map-entity-prefabs.md` §5.1: in a back-to-front batch a
  larger depth is drawn first (further back); a deferred batch keeps submission order and
  draws everything at its end; there is no depth buffer.
- "Step" below always means the wearable depth step **s = 0.000001**.
- A limb's **active sprite**, **deformable sprite** and **sprite params** are defined in §4.1.

---

## 2. Where characters are drawn (frame overview)

Before the scene passes (`world-rendering.md` §3.2, "before drawing"):

1. For every character: every limb refreshes its interpolated draw transform (§8).
2. Visibility check (§9). When a character's visibility changed since the last frame, each
   limb's lights are enabled (visible) or disabled (not visible), §7.

Passes that draw characters:

| Where | What |
|---|---|
| Light map composition (`world-rendering.md` §4.5 step 2) | limb light sprites → limb light map (§7.2) |
| Light map composition, "characters as silhouettes" (zoom > 0.5) | §10 |
| Highlight map (focused character) | §10.3 |
| Main scene, step 6 | §3 |
| After lighting, step 14 | front overlays (§11) |

Characters are inside the `scene` target, so the LOS overlay, water distortion and the
light map multiply apply to them as to items.

---

## 3. Main scene passes (step 6)

Characters are iterated from the **end** of the global character list (newest first).
A character takes part only if enabled and visible (§9). Two flags select the pass:

- **deformable**: at least one limb currently has a deformable sprite (its own, or an
  active exclusive conditional deformable sprite, §4.1);
- **draw last**: the character XML `drawlast` (vanilla: Latcher, Guardianrepairbot).

1. In the shared **back-to-front** batch (after items, hull decals, structures of depth
   0.5..0.9 and painted colours): characters that are neither deformable nor draw-last.
   Their sprites interleave with items by depth (§5); iteration order matters only for
   exact ties.
2. A new **deferred** batch, then in this order: (a) deformable, not draw-last;
   (b) deformable, draw-last; (c) not deformable, draw-last. Then the batch ends.
3. Level foreground objects follow (not characters).

### 3.1 Consequences of the deferred batch (derived, reproduce)

- Everything of batch 2 is drawn over everything of batch 1, whatever the depths: a
  deformable or draw-last character is never hidden behind an item or another character
  of batch 1.
- Within batch 2, newest-first iteration means the **oldest** character ends on top.
- Deformable meshes are **not** queued: each one is drawn on the render target at the
  moment its limb is drawn (§6.6), while the ordinary sprites of the same batch are queued
  and drawn when the batch ends. So inside batch 2, every non-deformed sprite (non-deformed
  limbs, wearables, decorative sprites, damaged overlays, all of pass 2c) lands **on top of
  every deformed mesh**. Deformed meshes among themselves keep call order (characters
  newest first, limbs back to front).
- A non-exclusive conditional deformable sprite on a character that counts as
  non-deformable is drawn immediately during batch 1, i.e. **under everything** of batch 1
  (derived edge case; vanilla does not appear to use it).

### 3.2 Character draw entry

- Not enabled → nothing.
- Simple physics active → no limbs; the main collider's outline is drawn instead (cyan for
  a player, magenta otherwise; black if the body is disabled, blue if asleep). Simple
  physics is used for far/offscreen characters, so this is rarely seen.
- `InvisibleTimer > 0` → only severed limbs are drawn.
- External highlight (a flag set by game logic; callers are out of scope) → every limb is drawn
  with override colour `lerp(white, orange, sin(3.5·t))`, `t` = total game time (§5.3).
- Depth offset (§4.3) is added to every limb's active sprite depth, the limbs are drawn in
  the draw order (§4.2), and the offset is removed again.

---

## 4. Depth

### 4.1 Sprite selection per limb

Limb XML children are read in document order (`character-params.md` §6.3 lists them):

- `<sprite>` → normal sprite; `<deformablesprite>` → deformable sprite plus its
  deformations (§6); `<damagedsprite>` → damaged overlay; `<conditionalsprite>` →
  conditional sprite (with `<sprite>` or `<deformablesprite>` child and `<conditional>`
  children); `<decorativesprite>` → decorative sprite; `<randomcolor colors="…">` → one
  colour picked at load from the **unsynced** stream; `<lightsource>` → limb light (§7);
  `<tintmask>`, `<huskmask>` → §5.4. A second `<sprite>` replaces the first for drawing while
  the colour params come from the first (edge case).
- Conditional sprite attributes: `exclusive` (false), `comparison` (`And`/`Or`, default the
  enum default `And`), `target` (`character` → conditions read the character, anything else
  → the limb). Its "active" flag is re-evaluated once per tick (limb visual update, §12).
- **Deformable sprite** of a limb = the first conditional sprite (in document order) that
  is exclusive, active and has a deformable sprite; else the limb's own deformable sprite.
- **Active sprite** = the first exclusive, active conditional sprite's sprite (its plain
  sprite, else its deformable sprite's sprite); else the limb's own deformable sprite's
  sprite; else `<sprite>`.
- **Sprite params** (colour, dead colour, ignore tint) = the deformable sprite params if
  the limb has `<deformablesprite>`, else the `<sprite>` params. A limb with neither is not
  drawn at all.
- Sprite element parsing follows `map-entity-prefabs.md` §2.2–2.3 with one addition: the
  source rect is multiplied by the ragdoll `sourcerectscale` (each component truncated).
  `depth` is clamped to [0.001, 0.999] (so vanilla `Depth="1"` reads 0.999). Character
  sprites are not lazily loaded.
- Texture path of a limb sprite, first that applies: the element's own `texture`; the
  variant character file's root `texture`; for a variant, the base species' ragdoll
  `texture`; the sprite params' `texture`, else the ragdoll `texture`. For humanoids the
  path then goes through the head rules of §13.1 (`[VAR]` replacement and sprite tags).
- **One path per limb for three kinds**: the decorative sprites, `<sprite>` and
  `<deformablesprite>` of a limb share a single resolved path — the one resolved for the
  first of them processed (decorative sprites are created first, then the children in
  document order). A later element's own `texture` is ignored once the path is set. The
  `<damagedsprite>` resolves its own path by the same rules (vanilla gives it a `texture`).
  Conditional sprites resolve their own: the child sprite's `texture`, else the ragdoll
  `texture`; a conditional sprite without any path is a console error. `<tintmask>` and
  `<huskmask>` use their own `texture` (humanoid rules applied).

### 4.2 Per-character layer and limb order

Rebuilt when the ragdoll's limbs are created, when a limb is added or removed, and on an
editor reset (not on flips, not per frame):

1. `start = 0.1 + 0.001 × k`, where `k` = number of characters in the global list other than
   this one. At spawn the ragdoll is built **before** the character joins the list, so the
   n-th character alive gets `0.1 + 0.001·(n−1)`. It is a count, not an index: after
   removals two characters can share a layer (then their limbs interleave by depth).
2. `inc = min(0.00005, 0.0009 / limbCount)`.
3. Sort the limbs **stably** by their default depth (the XML depth of the active sprite at
   load, after the clamp; ties keep limb id order, limbs being stored by id).
4. For each limb with an active sprite: depth = `start + rank × inc`. Exclusive conditional
   sprites of that limb get the same depth (their active sprite). Non-exclusive ones keep
   their XML depth (they draw at a relative depth anyway, §5.5).
5. Then each limb whose `inheritlimbdepth` names another limb type takes that limb's depth
   − 0.0000001.
6. Draw order = the sorted list reversed (largest depth first = back first). It is used by
   the deferred batch and as the tie order of the sorted batch.

The XML depth therefore only **ranks** the limbs of a character: a larger XML depth is
further back. The editor's description of the field ("1 is front") is the opposite of the
effect.

Exclusive conditional sprites that are not active at rebuild time still get the depth; a
conditional sprite that becomes active later uses the depth it was given here.

### 4.3 Depth offset (per draw)

Let `min`/`max` = the smallest/largest active-sprite depth over the limbs.

- Climbing a ladder (the secondary selected item has a ladder component), with
  `bg` = the ladder's background sprite depth and `item` = the ladder item's draw depth:
  - character x < ladder x (left side, in front of the rungs): if `max > bg` the offset is
    `max(bg − 0.01 − max, 0)` — always 0, an original quirk; else
    `max(item + 0.0001 − min, −min)`;
  - otherwise (right side, behind the rungs): `max(bg + 0.01 − min, 0)`.
- Otherwise, for the selected item then the secondary selected item: for each controller
  component that controls the user's pose, whose user is in position and is this
  character: if the item's sprite depth ≤ `max` or the controller draws its user behind,
  offset = `max(item + 0.0001 − min, −min)`; else `max(item − 0.0001 − max, 0)`. Later
  matches overwrite earlier ones.

The offset is added to every limb's active sprite depth for this draw only. Wearables,
decorative and damaged sprites follow because their depths are computed from the active
sprite depth during the draw.

### 4.4 Held items (hook, `C/Items/Item.cs`)

A held item's depth is derived from the holder's arm so it sits just behind the right arm
or just in front of the left arm: right hand → right upper arm depth + depth offset +
2·s, raised to at least (each worn sprite depth on that arm + s), then lowered to at most
(head depth + offset − s); left hand → left upper arm depth + offset − 2·s, lowered to at
most (worn depth − s), then raised to at least (head depth + offset + s). The item spec owns
the rest: `item-sprites.md` §6.10 (held items are drawn at the **interpolated** body
transform like the limbs, mirrored by the body facing; holdables worn on the head or in a
clothes slot use their own item depth, are drawn at the tick pose, and are not drawn while
a wearable of the same item is active).

---

## 5. Drawing one limb

### 5.1 Skip rules

Nothing is drawn when the limb has no sprite params, its `alpha` ≤ 0, or its body is
disabled. A severed limb whose fade timer exceeds its fade time draws nothing (and refreshes
its lights, §7).

### 5.2 Transform

- Position: the body's draw position (§8) plus the submarine draw position when the body
  is in a submarine.
- Rotation: the body's draw rotation (submitted negated because of the Y flip).
- Scale: `limb scale × ragdoll limbscale × ragdoll texturescale` (limb scale includes the
  ragdoll `limbscale`; variant scale per `character-params.md` §3.3).
- Origin: the sprite's pixel origin (`origin × source size`).
- Flip effect: horizontal when the body's `Dir` is −1; `mirrorhorizontally` toggles the
  horizontal flip; `mirrorvertically` adds a vertical flip (normal sprites only).
- When a limb flips (`ragdoll.md` §4), the pixel origin x of its active sprite — the
  deformable sprite's sprite if any, else the normal sprite — and of each conditional
  sprite becomes `sourceWidth − x`. Limbs that do not flip keep both their origin and
  `Dir`. Decorative and damaged sprites are not mirrored this way (§5.5).
- Flips do not change any depth: a human's "right" limbs stay nearest the viewer whichever
  way the character faces.

### 5.3 Colour

Inputs: sprite params `color` (white), `ignoretint` (false), `deadcolor` (white),
`deadcolortime` (0); ragdoll `color` (white); the head's skin colour (characters with info,
§13); the health face tint and body tint (`afflictions.md` §6.2); the limb burn overlay
strength `b` (0..1, `afflictions.md` §6.3); the limb `alpha` (0..1, status effects).

1. `base` = the random colour if any, else params `color`.
2. `tinted` = `base`; unless `ignoretint`: × ragdoll `color`; × skin colour; on the head
   limb only, lerp toward the face tint (made opaque) by face tint alpha/255; on every limb,
   lerp toward the body tint (opaque) by body tint alpha/255.
3. `brightness = max(1 − b, 0.2)` (b counts as 0 when `ignoretint`).
4. `color` = tinted rgb × brightness, alpha = tinted alpha. `untinted` = base rgb ×
   brightness, base alpha. `blank` = (brightness, brightness, brightness, 1).
5. Dead colour: while dead and the body is enabled, a dead timer grows by dt per tick up to
   `deadcolortime`; when > 0, `color` and `untinted` lerp toward `deadcolor` by
   timer/time.
6. An override colour (external highlight, silhouettes §10) replaces `color`, `untinted`
   and `blank`.
7. `color` and `blank` × `alpha`: only their alpha changes (the bundled colour type's
   `colour × number` leaves red, green and blue alone).
8. Severed limbs in their last second of fade: alpha of `color` and `untinted` × (fade time −
   timer).

Colour multiplications clamp per channel and float→byte conversions truncate
(`world-rendering.md` §1.2).

### 5.4 Base sprite

- With a deformable sprite: deform it with the active deformations (§6.4) — or reset it
  to no deformation when the list is empty — and draw it (§6.6) with `color`, the scale of
  §5.2, `mirrorhorizontally` as the extra mirror.
- Otherwise the normal active sprite with `color`. If the limb has a `<tintmask>` and no
  other effect is active on the batch, the sprite is drawn through the **threshold tint**
  shader:
  - inputs: base texel `B`, tint mask texel `M` (same UVs, so the mask has the base's
    layout), cutoff texel `K` (red channel), vertex colour `C` (= `color`),
    `highlightthreshold` `h` (0.6), `highlightmultiplier` `m` (0.8);
  - `hl = sat((B.rgb − h) × m)`, `T = sat(B.rgb × C.rgb + hl)`;
    output rgb = `T × M.rgb + B.rgb × (1 − M.rgb)`, alpha = `B.a × K × C.a`;
  - so only masked areas take the skin/tint colour (with bright texels pushed toward
    white), unmasked areas keep the raw texture colour — they are **not** darkened by burns
    or the dead colour;
  - cutoff texture: the `<huskmask>` texture while the husk sprite draws (§5.5 3b), sampled
    at UV × (base texture width / husk mask width); otherwise a white texture (no cutoff).
  - Sampling: the compiled shader in the install (`Content/Effects/thresholdtint_opengl.xnb`,
    the variant Linux/macOS load) binds base to slot 0, tint mask to slot 1, cutoff to
    slot 2 and declares **no** sampler states (the `.fx` source declares only textures), so
    the device states apply: slot 0 is the batch's linear-clamp; slots 1 and 2 are
    **linear-wrap** (the device default; the game only ever sets slot 1, to point-clamp for
    the LOS pass and back to linear-wrap right after). With the vanilla head (512-px sheet,
    128-px husk mask, ratio 4) the cutoff UVs run over [4c, 4c+1] × [4r, 4r+1] for head cell
    (c, r), so wrap maps each head cell onto the whole mask.
- Mask and husk mask paths go through the same humanoid path rules (§13.1).

### 5.5 Call order inside a limb

`d` starts at s and grows by s after each wearable or decorative sprite drawn. All depths
below are relative to the active sprite depth `D` *after* the §4.3 offset.

1. If the limb is not hidden (§5.7):
   a. base sprite (§5.4);
   b. each non-exclusive active conditional sprite, in document order: a deformable one is
      deformed with the active deformations and drawn as in §5.4; a plain one is drawn at
      depth `D − 50·s` with `color` and the same flips.
2. Light sprites of the limb's lights get effect "none" facing right, **vertical** flip
   facing left (the light's rotation already has π subtracted when facing left, §7).
3. If no worn item has "hide other wearables" (§5.6):
   a. herpes overlay (if loaded, not hidden by type, and space-herpes strength > 0):
      `blank` colour, alpha `min(2·strength/100, 1)`;
   b. husk overlay (if loaded and not hidden by type): `color`, alpha `color.a/255`,
      through the threshold shader (when no other effect is active and the limb has a
      `<huskmask>`) with a white cutoff and ratio 1. This draw sets **only** the cutoff
      parameters; shader parameters persist on the shared effect object and are applied
      when the batch is drawn, so the tint mask texture and the two highlight values are
      those of the last threshold-tinted sprite processed before it in that batch — for a
      vanilla human the head itself (sorted batch: head at `D` is drawn just before the husk
      at `D − d`; deferred batch: same call order). Result: the husk texture (128×128, UVs
      0..1) is tinted with the limb colour where the head mask sheet (`Human_<gender>_heads_mask.png`,
      the whole 512×512 sheet stretched over the husk via the wrap-free UVs 0..1) is white.
      Slot 0 is rebound to the husk texture after the parameters are applied, so the base
      is the husk texture;
   c. if the limb is not hidden: the "other" wearables in list order (§13.3), skipping the
      husk entry; a type hidden by some wearable's `hidewearablesoftype` is skipped, except
      hair, which draws the "hair with hat" sprite instead (if any). `blank` colour, alpha
      `color.a/255`.
4. Worn items' wearable sprites (hook, §5.6), with `blank` colour, alpha `color.a/255`.
5. If the limb's own sprite is not hidden and no worn item hides other wearables:
   a. decorative sprites (§5.8);
   b. damaged overlay, if the limb's damage overlay strength > 0 (always 1 on a severed
      limb) and it has a `<damagedsprite>`: `untinted` with its alpha × strength, the **active sprite's** origin, the body's
      draw rotation, the limb scale, the flip of step 2 (body `Dir`, mirror attributes),
      depth `D − d × max(1, 2 × worn item count)`.

The damaged overlay's own source rect is used unchanged: the vanilla head overlay
(`Human_damage.png`, 128×128) is the same for every head preset.

### 5.6 Wearables (hooks)

A wearable sprite (`S/Items/Components/Wearable.cs`) is drawn at the limb body's draw
position with these parameters:

- **Source rect**: with `inheritsourcerect` (default true except item wearables): if the
  wearable has `sheetindex` → (`active sprite source size × sheetindex`, active sprite
  source size); else on the head of a character with info → the head preset's sheet cell
  (§13.2); else the active sprite's source rect.
- **Origin**: with `inheritorigin` (default true except items) the active sprite's
  current origin (already mirrored by flips); otherwise the wearable's own origin, mirrored
  in x (`sourceWidth − x`) when the body faces left.
- **Depth**: own sprite depth, or with `inheritlimbdepth` (default true):
  `(depth limb's active depth) + relativedepth − d`, where the depth limb is `depthlimb` or
  this limb; with a `depthlimb` set, also − s × (items worn on that limb). Item wearables:
  outer-clothes slot −s, bag slot −4·s.
- **Colour**: `blank` × (item sprite colour for items; head hair colour for hair; facial
  hair colour for beards and moustaches; white otherwise); alpha = limb alpha argument ×
  wearable colour alpha (byte).
- **Scale**: wearable `scale` (1); with `inheritscale` (default true except items; also
  read from `inherittexturescale`) × ragdoll `texturescale` (unless `ignoretexturescale`)
  × limb own `scale` (unless `ignorelimbscale`) × ragdoll `limbscale` (unless
  `ignoreragdollscale`).
- **Rotation**: −(body draw rotation) − `rotation`° × `Dir`.
- **Flip effect**: as §5.5 step 2.
- **Hiding**: `hidelimb` hides the limb's own sprites (§5.7); `hidewearablesoftype` hides
  "other" wearables by type; an item with `hideotherwearables` makes it the only worn
  sprite drawn (others with `canbehiddenbyotherwearables` true are skipped, and steps 3 and
  5 of §5.5 are skipped); `canbehiddenbyitem` (identifiers or tags of other worn items)
  skips a worn sprite.
- **Alpha clip**: if a worn item has `alphaclipotherwearables`, every other wearable on that
  limb is drawn through the clip shader: a pixel survives only where it maps inside the
  clipper sprite's source rect and the clipper's alpha, taken as the minimum over the pixel
  and its four neighbours one clipper texel apart (texel = 2 / clipper texture width), is ≥
  2/255. The mapping wearable-UV → clipper-UV comes from the two sprites' screen quads
  (same position, own origin/rotation/scale, the limb's flip). Hook for the items spec.

### 5.7 Hiding a limb

The limb's own sprites (§5.5 step 1, "other" wearables, decorative/damaged) are skipped when
the limb is hidden by `hide`, by a status effect, or by any of its other or worn wearables
with `hidelimb`. `inherithiding` copies that state from another limb type. A limb replaced
by a prosthesis is hidden only through the prosthesis' wearable `hidelimb`.

### 5.8 Decorative sprites on limbs

Attributes and resting values: `map-entity-prefabs.md` §4.7. Limb-specific rules:

- Random groups are **not** applied to limbs: every decorative sprite is a candidate.
- Once per tick (limb visual update): a sprite is active iff all its active conditionals
  match the limb; if active and all its animation conditionals match, its offset and
  rotation animation states advance by dt. The scale state never advances on limbs.
- Random factors (offset multiplier per axis in [−1, 1], rotation and scale factors in
  [0, 1]) are drawn once per sprite from the unsynced stream.
- Draw: offset = animated offset × limb scale, rotated by the body's **current physics
  rotation** (not the interpolated one); position = body draw position + offset; rotation
  = −(physics rotation) + animated rotation; scale = animated scale × limb scale (no
  texturescale); origin = the decorative sprite's own origin, **not mirrored** on flips;
  effect = limb effect XOR the decorative flips; colour = decorative colour rgb ×
  brightness, its own alpha (ignores tint, limb alpha and fade), lerped to the dead colour
  like §5.3; depth `D − d`.
- `blinkfrequency` is ignored on limbs (the limb's own state update has no blink).
- Animated values (state `t` in seconds; speeds as written in XML; `P` = §6.9;
  `noise(t, v)` = with `v' = 0.1·v`: `t ← t mod (1/v')`, `u = t·v'`,
  `(P(u, u) − 0.5, P(u+0.5, u+0.5) − 0.5)`; every `mod` also stores the wrapped state back):
  - **offset** (only when `offsetanimspeed` `v` > 0, else the plain `offset`):
    `Sine`: `t ← t mod (2π/v)`, `offset · sin(v·t)`; `Circle`: same wrap,
    `offset ⊙ (cos(v·t), sin(v·t))`; `Noise`: `offset ⊙ noise(t, v)`; `None`: `offset`.
    Then `+ randomoffset ⊙ multiplier`.
  - **rotation** (`rotation` and `rotationspeed` in degrees → radians `ρ`, `ω`; random part
    `lerp(randomrotation.x, randomrotation.y, factor)` in radians):
    `Sine`: `t ← t mod (2π/|ω|)`, `ρ·sin(ω·t)` + random; `Noise`: `t ← t mod (1/|ω|)`,
    `ρ·(P(|ω|·t, |ω|·t) − 0.5)` + random; otherwise `ρ + ω·t` + random (continuous spin).
    With `ω = 0` the wrap divisor is +∞ and `t mod ∞ = t` (IEEE remainder), so `Sine`
    gives the random part only and `Noise` gives `ρ·(P(0, 0) − 0.5)` + random.
  - **scale** (uniform base `s` = `scale`, or `lerp(randomscale.x, randomscale.y, factor)`
    when `randomscale` ≠ 0; vector result): only with `scaleanimspeed` `v` > 0 —
    `Sine`: `t ← t mod (2π/v)`, `s·(1 + amount·sin(v·t))`; `Noise`:
    `s·(1 + amount ⊙ noise(t, v))`. On limbs the scale state stays 0, so `Sine` gives `s`
    and `Noise` gives `s·(1 + amount ⊙ (P(0,0) − 0.5, P(0.5,0.5) − 0.5))`.

---

## 6. Deformable sprites

### 6.1 Element

`<deformablesprite>` is a sprite element (§4.1) plus:

| Attribute | Default | Meaning |
|---|---|---|
| `subdivisions` (else `resolution`) | 1,1 | mesh cells in x and y (vertices = cells + 1); ≤ 0 on an axis is an exception (the character fails to load) |

Children: `<spritedeformation>` elements (§6.3). Vanilla (`Content/Characters/**`, elements
inside XML comments excluded) has 556 deformable sprites: `subdivisions` 5,5 (192),
10,5 (48), 3,3 (9), 15,15 (9), 5,10 (2), 5,15 (1), 10,10 (1), and **294 without the
attribute** (default 1×1 mesh). 74 of those 1×1 sprites have deformations: their mesh is a
single quad, so only the four corner values of the deformation grid have any effect (the
interior of the grid is never sampled).

### 6.2 Mesh and draw transform

- Vertices on a regular grid over the source rect: local position `(u·w, v·h)` in source
  pixels, `u = i/cellsX`, `v = j/cellsY`, `v` growing downwards in the texture.
- Two UV sets: normal (source rect left→right) and mirrored (right→left). When the
  sprite is created with "invert" (light sprites only), the mirrored set is replaced by a
  top↔bottom swap instead (hook for lights).
- Mesh buffers are shared between deformable sprites with the same texture, subdivisions
  and source rect (no visible effect).
- Draw: each vertex gets its deformation offset (§6.5, source pixels) added to its local
  position, then: minus the pixel origin; scale `(sx, −sy)` (the minus turns texture-down
  into world-up); rotation by the body's draw rotation; translation to the body's draw
  position (world, Y up, plus sub offset); then the camera's shader transform
  (`world-rendering.md` §2.1). Colour = vertex white × the limb colour (all four channels);
  pixel = texel × colour.
- Mirror: the mirrored UV set is used when the body's `Dir` is −1, toggled by
  `mirrorhorizontally`. The geometry is not mirrored; the origin already was (§5.2).
- Blend/sampler: the mesh draw sets neither, and the compiled deform shader declares no
  sampler state (one sampler, slot 0, `Content/Effects/deformshader_opengl.xnb`), so the
  device state left by the last batch that was *set up* applies. In the main scene that is
  the back-to-front batch of §3 step 1 (a deferred batch sets the device up only at its
  end): **NonPremultiplied, linear-clamp**. In the light map silhouette pass, the previous
  batch is the non-deformable silhouette batch: NonPremultiplied, linear-clamp.
- No depth is used (the depth is passed as z with no depth buffer).

### 6.3 Deformation elements

Common attributes (all types):

| Attribute | Default | Meaning |
|---|---|---|
| `type` (`typename` is the fallback for the type name) | — | `inflate`, `custom`, `noise`, `bendjoint`/`jointbend`, `reacttotriggerers` (case-insensitive) |
| `resolution` | 2,2 | value grid, clamped to 2..15 per axis (shader limit 15×15); < 2 logs a warning |
| `strength` | 1 | multiplier |
| `blendmode` | `Add` | `Add`, `Multiply`, `Override` |
| `maxrotation` | 90 | degrees, joint bend clamp |
| `sync` | −1 | ≥ 0: limbs of the same ragdoll share one instance per (type name, sync) — first created wins |
| `usemovementsine` | false | phase driven by the walk cycle (§6.7) |
| `sineoffset` | 0 | × π, with `usemovementsine` |
| `stopwhenhostisdead` | false | no updates while dead |
| `onlyinwater` | false | no updates while the ragdoll is not in water |

An unknown type is a console error and the deformation is skipped; the sprite still
draws. Vanilla loads no unknown type (`Legacymantis` has `type="bezier"` elements, but all
of them are inside XML comments). Every
deformation instance belongs to the ragdoll's deformation list (updated once each, §6.7)
and to the limbs that reference it.

Type parameters:

| Type | Attribute | Default |
|---|---|---|
| inflate | `frequency` | 0 |
| | `scale` | 1 |
| custom | `frequency` | 0 |
| | `amplitude` | 1 |
| | `row0`, `row1`, … | space-separated `x,y` vectors, one string per row |
| noise | `frequency` | 0 |
| | `amplitude` | 1 |
| | `changespeed` | 0 |
| reacttotriggerers | `falloff` | 0 |
| | `maxdeformation` | 1 |
| | `reactionspeed` | 10 |
| | `recoverspeed` | 0.05 |
| bendjoint | (common only) | |

Vanilla counts (loaded elements, XML comments excluded): bendjoint 253, noise 187,
custom 172, inflate 51.

### 6.4 Active deformations of a limb

Refreshed once per tick (limb visual update). Without conditional sprites: all the limb's
deformations. With conditional sprites: the limb's own deformable sprite's deformations
only if the limb's current deformable sprite is its own, plus those of every active
conditional deformable sprite. Non-exclusive conditional deformable sprites use the same
active list (§5.5 step 1b).

### 6.5 Combining into one grid

Given the active deformations, the deformable sprite size `S` (pixel `size` of the
sprite = source size × `size` attribute) and the flip state:

1. Every deformation must have the same resolution; if not, a console error and all are
   set to the smallest (by x+y) resolution.
2. Start from a zero grid `R` of that resolution. For each deformation in list order, get
   its grid `G` and multiplier `k` (§6.6–6.8) and apply per point:
   `Override`: `R = G·S·k`; `Add`: `R += G·S·k`; `Multiply`: `R *= G·k` (no size factor).
   (`·S` is per axis.)
3. The grid is the per-vertex offset field: the shader maps each mesh vertex's normalized
   position (from its UV relative to the UV rect, so mirrored meshes index by geometry,
   not texture) onto the grid and **bilinearly** interpolates the four surrounding values.
   Grid and mesh resolutions may differ. The shader finds the cell by
   `floor(n·(R−1))` (clamped to `R−1`) and the weights by the float remainder of `n` by
   `1/(R−1)`; because bilinear interpolation is continuous across cell borders, a vertex
   exactly on a border gets the same value whichever cell rounding picks, and at `n = 1`
   both neighbours are the clamped last value. So the result equals exact bilinear
   interpolation of the grid up to float rounding.
4. The flip state given to the deformations is the ragdoll's flipped flag (not the limb's
   `Dir`).

### 6.6 Inflate, custom, noise

- **Inflate**: a fixed grid built at load. For point `(x, y)`: `nx = x/(Rx−1)`,
  `ny = y/(Rx−1)` (**Rx for both** — a quirk with non-square grids); `c = (nx−0.5, ny−0.5)`,
  `r = 2|c|`; zero at the centre; else `t = min(r, 1)`, value `= (c/r) · t·(2 − t)`.
  Note `c/r = c/(2|c|)` has length **0.5**, so the value's length is `t·(2 − t)/2`
  (at most 0.5, reached where `r ≥ 1`); this matches the reference (the direction is
  divided by the doubled distance). Points are pushed outward; the offset grows quickly
  near the centre (slope 2 at r = 0) and levels off at r = 1, so the inner area stretches
  most. Phase starts at a random value in [0, 2π) (unsynced).
  Multiplier: `frequency ≤ 0` → `scale`; else `(sin(phase)+1)/2 · scale`; then × `strength`.
  Update: `phase = (phase + dt·frequency) mod 2π` (unless driven by the walk cycle).
- **Custom**: rows give the grid as written (`rowN` = row N, entries = columns); it is
  resized to `resolution` by bilinear interpolation (source position `x/(newW−1)·(oldW−1)`,
  neighbours clamped). A second grid with columns reversed is used while flipped (values
  are **not** negated). Multiplier: `frequency ≤ 0` → `amplitude`; else
  `sin(phase) · amplitude`; × `strength`. Phase and update as inflate.
- **Noise**: grid value at `(x, y)`: `nx = x/(Rx−1)·frequency`, `ny = y/(Rx−1)·frequency`
  (again Rx for both); value = `(P(nx+φ, ny+φ) − 0.5, P(ny−φ, nx−φ) − 0.5)` with `P` the
  noise map of §6.9. `φ` starts random in [0, 255) (unsynced). Multiplier =
  `amplitude · strength`. Update when `changespeed > 0`: `φ = (φ + dt·changespeed/100)
  mod 1`, rebuild the grid. With the default frequency 0 every point has the same value (a
  uniform shift).

### 6.7 Joint bend

Inputs are set every tick (when the character is visible) from each limb joint, **before**
the deformations update:

1. Only if **both** joint limbs have a bend deformation among their active deformations.
2. `strength = clamp(|upper − lower| / π, 0, 1)` (joint limits in radians; welds have
   0 → no bend). `a = jointAngle × strength`, joint angle = body B angle − body A angle −
   reference angle, from the current physics state (not interpolated).
3. For limb A use the joint's local anchor A and angle −a; for limb B anchor B and +a. Set
   the deformation's size to the limb's deformable sprite size `S`. Reference point:
   `p = (100·anchor.x, −100·anchor.y) + pixel origin`, divided by `S` per axis (derived:
   the anchor is in scaled world units while origin and size are texture pixels, so the
   point is off for ragdolls with `limbscale`/`jointscale` ≠ 1; reproduce).
4. Side: if |anchor.x| > |anchor.y|: x > 0 → right bend, else left; otherwise y > 0 → up,
   else down. That side's angle = the value clamped to ±`maxrotation`°, its reference point
   = `p`. Other sides keep their previous values (start: 0, reference points right
   (1, 0.5), left (0, 0.5), up (0.5, 0), down (0.5, 1)).

Update (once per tick): for every grid point `n = (x/(Rx−1), y/(Ry−1))`, start from 0 and
for each side whose angle magnitude > 0.001:

- weight `w`: right `2(n.x − 0.5)`, left `2(0.5 − n.x)`, down `2(n.y − 0.5)`,
  up `2(0.5 − n.y)`; only points with `w > 0` (the far half) move;
- rotate `n` about the side's reference point by `angle · w · strength` (standard 2-D
  rotation in the grid's y-down space); `offset = rotated − n`;
- left/right: `offset.x × S.y/S.x`; up/down: `offset.y × S.x/S.y`; add.

Multiplier 1 (strength is already applied); the combine step multiplies by `S`.

### 6.8 React to triggerers (positional)

Grid starts at zero. Update: points with |v|² < 0.000001 become 0; otherwise
`v −= clampLength(v, recoverspeed) · dt` (no update when `recoverspeed ≤ 0`). The only
code that pushes it is the level object trigger reaction (`C/Map/Levels/LevelObjects/LevelObject.cs`);
nothing pushes limb deformations, so on characters it stays zero (the push:
`level-objects.md` §6.3). Multiplier 1.

### 6.9 Noise map

`P(x, y)`: a 256×256 table built once: each cell `(i, j)` = sum over 4 octaves of improved
Perlin noise (Ken Perlin's 2002 algorithm with his reference permutation table, 3-D,
gradient choice from the low 4 hash bits) at `(i/256·f, j/256·f, 0.5·f)` with `f` = 10, 20,
40, 80 and amplitudes 3, 1.5, 0.75, 0.375; the whole table is then normalized to 0..1 by its
min and max. Lookup: `x = |x| mod 1`, folded: `X = x < 0.5 ? 2x·256 : 256 − 2(x−0.5)·256`,
capped at 255 (same for y); bilinear between floor and ceil cells with weights
`X mod 1`, `Y mod 1`. The same `P` is the "perlin" of `animation.md` (resolves its
UNVERIFIED algorithm note) and `handheld-weapons.md`. Exact arithmetic (octave sum of the
0–1 noise, single-precision table and normalization): `perlin-noise.md` §3.

### 6.10 Update order and gating

In the ragdoll's tick (after the body steps, `ragdoll.md` §5), only while the character is
visible: joint bend inputs (§6.7), then each deformation of the ragdoll once: skipped while
dead if `stopwhenhostisdead`; skipped when not in water if `onlyinwater`; with
`usemovementsine` its phase is set to `wrap2π(WalkPos · frequency + π · sineoffset)` and it
is **not** updated (so a joint bend or noise deformation with this flag never changes);
otherwise updated with dt. Skipped deformations keep drawing their last state.

---

## 7. Limb lights

### 7.1 Setup

Each `<lightsource>` child (light parameters: `world-rendering.md` §4.1) is parented to the
limb body; its sprite scale = limb scale × `texturescale`; a limb random colour replaces the
light's rgb (alpha kept). The initial colour and sprite alpha override are remembered.

### 7.2 Per tick and per frame

- Tick (limb visual update): light sub = body sub; rotation = body rotation, minus π when
  the limb faces left; light sprite depth (and deformable light sprite depth) = the limb's
  active sprite depth; enabled = not disabled by visibility, character enabled, limb sprite
  not hidden (§5.7, ignoring prosthesis replacement), not severed; then the light's own
  conditionals may switch it off.
- Deformable light sprites receive the limb's combined deformation, recomputed with the
  custom rows reversed vertically and the custom sine phase negated when the limb faces
  left (original legacy fix; hook for the light spec).
- Visibility change (§2) disables or re-enables all lights of the character's limbs.
- Death (fish): the death animation fades light colours to transparent (`animation.md`).
- Limb light sprites are not drawn with ordinary light sprites: they go into the **limb
  light map** (cleared opaque black, back-to-front by their limb depth, NonPremultiplied,
  so they occlude each other), skipping limbs whose sprite is hidden; the limb light map is
  then added to the light map after the character silhouettes (`world-rendering.md` §4.5).

---

## 8. Interpolation

Each limb body's draw transform (`ragdoll.md` §11): position = 100 × (lerp(previous,
current, α) + network draw offset) px, rotation = interpolated rotation + rotation offset,
α = the fixed-update accumulator fraction. It is refreshed at the start of the frame and
again (same values) when the body draws. A non-interpolated refresh (teleports) snaps
previous to current. Decorative sprites (§5.8) and joint bends (§6.7) read the current,
non-interpolated rotation/angle.

---

## 9. Culling

A character is visible when enabled and at least one limb is near the view: with
`e = max(limb body max extent in px, range of each of its lights)`, the limb's draw position
must satisfy `view.left − e ≤ x ≤ view.right + e` and
`view.top − view.height − e ≤ y ≤ view.top + e` (world view rectangle, top = Y of its upper
edge). Invisible characters are skipped by every character pass, their ragdoll visual
update (deformations) does not run, and their limb lights are disabled.

---

## 10. Characters in the light map and highlight map

### 10.1 Silhouettes (gameplay; only when camera zoom > 0.5)

After the light sprites and highlights are added to the light map and before the limb
light map and light volumes, characters are drawn into the light map so they hide light
sprites and highlights behind them:

- Characters taken: in a hull, enabled, visible, not invisible (timer), not the character
  the controlled character is focusing. Order: the global list from the start.
- Colour: the hull's ambient light × (its alpha/255), made opaque; black when the hull's
  ambient is fully transparent black (the default).
- First a deferred batch (NonPremultiplied) with the "solid vertex colour" pixel shader for
  every non-deformable limb of these characters, drawn with the full limb draw (§5) but the
  override colour: output = vertex colour × texel alpha (all four channels), so the limb's
  shape is filled with the ambient colour. Held items are drawn too, solid black.
- Then a second deferred batch without an effect for the deformable limbs, the deform
  shader switched to its "solid vertex colour" variant (same rule).
- Derived side effects to reproduce: wearables with alpha clip swap in the clip shader and
  so draw textured (× the override colour) instead of solid; in the second batch the
  non-deformed parts of deformable limbs (wearables, overlays) draw textured × override
  colour; the threshold tint is not used (another effect is active).
- At zoom ≤ 0.5 characters do not occlude light sprites (`world-rendering.md` §10).

### 10.2 Limb light map

§7.2.

### 10.3 Highlight map (hook)

A focused character is drawn into the highlight map with solid light blue (sprites and
deformable meshes), additive; the light manager spec owns the rest.

---

## 11. Front overlays (after lighting, step 14; hooks)

Drawn for every character in list order in a deferred batch: nothing when disabled,
invisible (timer) or in simple physics. Debug ragdoll draw; then, unless the HUD is
hidden: name tag (only at zoom > 0.4, offset above the character by a smoothed "HUD info
height" that ducks under hull ceilings with 30 px padding, text pixel-snapped, black shadow
offset by 1/zoom), campaign/pet icons, enemy health bar (100×15 world units, when vitality
< 98 % and allowed by the health bar setting), textless speech bubble. Name tags of
characters below the controlled character's floor are hidden when LOS is on. Specified in
`character-hud.md` §12.

---

## 12. Visual update per tick (client)

In the ragdoll's limb loop (`ragdoll.md` §7.3), for each limb with an enabled body: dead
colour timer (§5.3), wet timer and drip particles (particles spec), conditional sprite
checks (§4.1), limb lights (§7.2), decorative sprite states (§5.8), active deformations
(§6.4). Then, at the end of the ragdoll update and only for visible characters: joint bend
inputs and deformation updates (§6.10).

---

## 13. Human head and attachments

### 13.1 Paths, variables and sprite tags

- Head presets: `<Heads><Head tags="…" sheetindex="c,r"/>`. Legacy attributes become tags:
  `id` → `head<id>`, `gender`, `race`.
- `<Vars><Var var="GENDER" tags="female,male"/>`: in a humanoid's texture paths each `[KEY]`
  (case-insensitive) is replaced by the head preset tag that belongs to that variable's list
  (the first such tag; presets have one), or by nothing when the preset has none. A character
  without `<Vars>` (mods in the old format) has the one variable `GENDER` with `female,male`.
- Head attachments in the old format: `gender` becomes a tag, `headspriteid` above 0 the tag
  `head<id>`, beside those of `tags`.
- Sprite tags: the head limb's `<sprite texture>` (after replacement) names a file; every
  file in that folder ending in `.png` (case-insensitive; hidden files skipped) whose name
  without extension, cut at the first `[`, equals that name (case-sensitive) is a
  candidate; the **first one the OS enumerates** wins (the original uses the unsorted .NET
  directory listing: name order on Windows/NTFS, directory-entry order on Linux, so with
  several candidates — including the untagged file itself, which yields no tags — the
  result is platform-dependent; Abyssal's choice is decision D1). Tags = the pieces
  between `[` and `]` of the full path, the last piece (the extension part) dropped. Then each humanoid limb
  texture `name.png` becomes `name[tag1][tag2].png` if that file exists, else stays.
  Vanilla has no tagged files.
- So vanilla: `Human_[GENDER].png` → `Human_male.png` / `Human_female.png` (512×256),
  heads `Human_male_heads.png` (512×512, 4×4 cells of 128), masks likewise.

### 13.2 Head sheet cell

Every time the head limb draws (and when wearables inherit the source rect), the head
sprite's source rect is moved to `(w·c, h·r)` with `(w, h)` its current size and `(c, r)`
the preset's `sheetindex` — the XML position of the head rect is ignored. The size and
pixel origin are unchanged.

### 13.3 Attachment lists and random picks

- From `<HeadAttachments>`, `<Wearable type tags commonness>` elements whose tags are a
  subset of the head preset's tags (untagged = always) form, per type, a list with an
  **empty entry first**: hairs `[empty(commonness 0.1)] + matches`; beards, moustaches and
  face attachments `[empty(1)] + matches`. The stored index points into this list
  (0 = none).
- New character info (with `specifiertags`), in this order on one stream: the
  constructor's stream argument, which defaults to **unsynced**; every creator in the
  reference uses the default (hires, campaign start crew, respawns, clients' own
  characters, clinic patients, test mode, tutorials, console spawns, characters spawned
  without info) except NPC human prefabs (`S/Characters/HumanPrefab.cs`), which pass their
  caller's stream. In multiplayer the resulting indices and colours travel with the
  character info, so other peers do not re-roll them.
  1. head preset: `GetRandom` on the preset array (`random.md`: 1 draw,
     `Range(0, count)`, no sorting);
  2. hair, beard, moustache, face attachment: weighted pick (`random.md` §3.5; weight
     `commonness`, default 1) over the list (one draw each, even for a one-entry list);
  3. hair colour, facial hair colour, skin colour: weighted picks from the root
     `haircolors`, `facialhaircolors`, `skincolors` tuples `(#rrggbb, weight)` (defaults:
     WhiteSmoke, WhiteSmoke, (255,215,200)).
  Loaded characters keep their saved indices and colours; a loaded colour of exactly
  black is re-picked from the **unsynced** stream.
- Vanilla human: 16 hairs per gender (P(bald) = 0.1/16.1), 16 beards for males (P(none) =
  1/17), no moustaches, 15 face attachments for both genders with weights 0.01–0.05
  (sum 0.26, P(none) ≈ 0.79).
- `replacewhenwearinghat` on the chosen hair gives the "hair with hat" index (falls back to
  the hair itself when out of range).

### 13.4 Attaching to the head limb

When the character is created (and when the head is reloaded), the head limb's "other"
wearables are rebuilt in this order: face attachment sprites, beard, moustache, hair (each
element's `<sprite>` children). Missing elements set the index to 0. Then (client): the
"hair with hat" sprite, the husk sprite (inserted first in the list when the character's
`husk` flag is set; drawn by §5.5 3b, skipped in 3c), the herpes sprite, and the
"hidden types" set. Husk and herpes sprites come from the `Husk`/`Herpes` wearables
matching the head tags (vanilla: `Human_husk.png` with `hidewearablesoftype="Beard"`,
`Human_karma.png`).

Attachment sprites use the wearable defaults for non-items (§5.6): source rect = the head
size at their own `sheetindex` (128×128 cells), head origin, head depth − d, head scale,
hair or facial hair colour. Later entries are in front: hair over moustache over beard
over face attachment. Item wearables (job clothing) come after and are in front by their
own rules.

---

## 14. Constants

| Name | Value | Use |
|---|---|---|
| layer base | 0.1 | §4.2 |
| layer per character | 0.001 | §4.2 |
| limb increment | min(0.00005, 0.0009/limbs) | §4.2 |
| inherited limb depth | −0.0000001 | §4.2 |
| wearable step s | 0.000001 | §5.5, §5.6 |
| plain non-exclusive conditional sprite | D − 50·s | §5.5 |
| damaged overlay depth | D − d·max(1, 2·worn items) | §5.5 |
| outer clothes / bag | −s / −4·s | §5.6 |
| held item offsets | ±2·s, ±s | §4.4 |
| ladder offsets | ±0.01 (background), +0.0001 (item) | §4.3 |
| controller offsets | ±0.0001 | §4.3 |
| burn minimum brightness | 0.2 | §5.3 |
| highlight pulse | lerp(white, orange, sin(3.5·t)) | §3.2 |
| tint mask threshold / multiplier | 0.6 / 0.8 | §5.4 |
| herpes alpha | min(2·strength/100, 1) | §5.5 |
| severed fade | last 1 s linear | §5.3 |
| alpha clip cutoff | 2/255, neighbour distance 2/width | §5.6 |
| deformation grid | 2..15 per axis, default 2×2 | §6.3 |
| deformable subdivisions default | 1×1 | §6.1 |
| joint bend side threshold | 0.001 rad | §6.7 |
| noise map | 256², 4 octaves, f 10, amp 3, persistence 0.5, z 0.5·f | §6.9 |
| noise change speed scale | /100 | §6.6 |
| positional defaults | falloff 0, max 1, reaction 10, recover 0.05 | §6.8 |
| silhouette zoom threshold | > 0.5 | §10.1 |
| name tag zoom threshold | > 0.4 | §11 |
| health bar | 100×15, < 98 % vitality | §11 |
| empty hair weight | 0.1 | §13.3 |
| default skin colour | (255, 215, 200) | §13.3 |

---

## 15. Worked examples

### 15.1 Default human, draw order and depths

Ragdoll (`HumanDefaultRagdoll.xml`): `limbscale` 0.5, `texturescale` 1,
`spritesheetorientation` 180, 15 limbs → `inc` = 0.00005. First character spawned (k = 0):

| Rank | Limb (id) | XML depth | Final depth | Sprite scale |
|---|---|---|---|---|
| 0 | RightForearm (14) | 0.01 | 0.10000 (front) | 0.5 |
| 1 | RightHand (3) | 0.015 | 0.10005 | 0.5 |
| 2 | RightArm (2) | 0.02 | 0.10010 | 0.5 |
| 3 | Head (1) | 0.05 | 0.10015 | 0.25 |
| 4 | Torso (0) | 0.06 | 0.10020 | 0.5 |
| 5 | RightThigh (9) | 0.12 | 0.10025 | 0.5 |
| 6 | RightLeg (10) | 0.121 | 0.10030 | 0.5 |
| 7 | Waist (12) | 0.121 | 0.10035 | 0.5 |
| 8 | RightFoot (11) | 0.122 | 0.10040 | 0.5 |
| 9 | LeftThigh (6) | 0.13 | 0.10045 | 0.5 |
| 10 | LeftLeg (7) | 0.131 | 0.10050 | 0.5 |
| 11 | LeftFoot (8) | 0.132 | 0.10055 | 0.5 |
| 12 | LeftArm (4) | 0.14 | 0.10060 | 0.5 |
| 13 | LeftForearm (13) | 0.15 | 0.10065 | 0.5 |
| 14 | LeftHand (5) | 0.16 | 0.10070 (back) | 0.5 |

RightLeg and Waist tie at 0.121 and keep id order. Draw order (deferred): LeftHand first,
RightForearm last. A second human spawned while the first exists uses 0.101…0.10170 and is
entirely behind the first in the sorted batch.

Head of a male with preset `head6` (`sheetindex` 1,1), hair "Hair 3" (sheetindex 2,0), a
beard, no face attachment: head source rect (128, 128, 128, 128) of
`Human_male_heads.png`, drawn at depth 0.10015 through the tint shader (skin colour) with
scale 0.25; beard at 0.10015 − 1·s = 0.100149, rect (col·128, row·128) of
`Human_beards.png`, facial hair colour; hair at 0.100148, rect (256, 0, 128, 128) of
`Human_male_hair.png`, hair colour; damaged overlay (when damaged) at
0.10015 − 3·s = 0.100147 (d = 3 s after two wearables, no worn items). Uniform and helmet
sprites of job items come after the hair (hooks).

### 15.2 Facing left

The same human after a flip: depths unchanged; every flipping limb's origin x becomes
`w − x` (hand origin 0.44·64 = 28.16 → 35.84 px); sprites drawn with the horizontal flip
effect; hair/beard inherit the head origin and mirror with it; light sprites (none on
humans) would get a vertical flip.

### 15.3 Inflate grid 5×5

`resolution` 5,5, point (4, 2): `n = (1, 0.5)`, `c = (0.5, 0)`, `r = 1`, `c/r = (0.5, 0)`,
`t = 1`, value `(0.5, 0)·1·1 = (0.5, 0)`. With `scale` 0.5, `frequency` 0, strength 1 and a
128-px wide sprite, the right-middle vertex moves `0.5 · 128 · 0.5 = 32` px right (before
the limb scale). Point (1, 2): `n = (0.25, 0.5)`, `c = (−0.25, 0)`, `r = 0.5`,
`c/r = (−0.5, 0)`, `t = 0.5`, value `(−0.5, 0)·0.5·1.5 = (−0.375, 0)`. Corner (4, 4):
`c = (0.5, 0.5)`, `r = √2 ≈ 1.414`, `t = 1`, value `c/r ≈ (0.3536, 0.3536)`.

### 15.4 Joint bend

A joint with limits −45°..+45° (`|upper − lower|` = π/2 → strength 0.5) bent 40°: limb B
gets +20° (clamped by `maxrotation` 20 in vanilla), applied on the side of its anchor; grid
points on that half rotate about the anchor point with weight growing from 0 at the middle
to 1 at the edge.

---

## 16. Edge cases and errors

- Limb without `<sprite>` and `<deformablesprite>`: not drawn; its lights still work.
- Deformable `subdivisions` ≤ 0: exception at character creation (the original fails to
  spawn the character); Abyssal reports the error and refuses the character.
- Unknown deformation type: console error, deformation skipped (none in loaded vanilla data).
- Deformations of one sprite with different resolutions: console error, all reduced to the
  smallest.
- Hair/beard/moustache/face attachment index out of range (saves, mods): warning, treated
  as none.
- Missing texture file: the sprite draws nothing (`map-entity-prefabs.md` §2.5).
- Two characters on the same layer after removals: limbs interleave by depth (reproduce;
  do not "fix").

---

## 17. UNVERIFIED (needs the running game)

Everything above is settled from the reference source, the install's data (including the
compiled shaders) and the MonoGame/Farseer sources. These derived consequences are not yet
confirmed on screen; each check uses the original game (1.15.40.0, Linux build, test mode):

1. Deferred-batch layering (§3.1). Check: spawn a crawler (deformable) and stand it in front
   of a cabinet item; the crawler must draw over the cabinet even where the cabinet's depth
   is smaller. Spawn two crawlers overlapping: the one spawned first must be on top.
2. Husk overlay tint (§5.5 3b). Check: give a human with a dark skin colour full husk
   infection; screenshot the head at zoom 2 and compare with a render that tints the husk
   texture through the stretched head mask sheet.
3. Ladder "always 0" offset (§4.3). Check: climb a ladder from its left side; the character
   must draw at its normal depth (in front of the rungs only if its limbs already are).
4. Joint bend reference point for `limbscale`/`jointscale` ≠ 1 (§6.7). Check: a hammerhead
   (joint-bend tail) turning sharply, frame-stepped; compare the bend pivot with a render
   using the formula as written.

---

## 18. Test plan

Unit tests (hand-written fixtures, no install):
- Layer and order: fixture ragdolls with tied depths, `inheritlimbdepth`, 3 and 40 limbs
  (increment cap), k = 0/1/5 characters; expected depths and draw order.
- Depth offset: ladder left/right, controller in front/behind; including the "always 0"
  branch.
- Colour pipeline: tint/skin/face/body tint, burn, dead colour, alpha, severed fade, byte
  truncation; threshold tint maths on sample texels.
- Wearable parameters: inherited source rect with sheet index, origin mirroring, depth
  with `depthlimb`, outer clothes/bag, scale flags, rotation sign.
- Deformations: inflate grid (Rx quirk), custom resize and flipped columns, noise with a
  fixed φ (after the noise map is implemented: compare `P` at sample points against values
  computed with the reference algorithm description), joint bend sides and clamps,
  blend modes, mismatched resolutions.
- Head: `[GENDER]` replacement, sheet cell, attachment lists with empty entries, weighted
  pick sequence on a seeded stream (draw count per pick).
- Culling bounds and light range extension.

Parity (install, `#[ignore]`, `crates/abyssal-parity`):
- Load every vanilla ragdoll: default depths sorted, deformable flags, deformation counts by
  type and subdivisions match the counts in §6.1/§6.3 (comments excluded); no unknown-type
  errors.
- Screenshot parity (fixed seed, test mode, lighting on and off, zoom 1 and 0.4):
  (a) one human of each gender, two head presets, facing right and left, standing;
  (b) two humans overlapping (layer order); (c) a human on a ladder, both sides;
  (d) a crawler and a hammerhead (deformable, joint bend) swimming — compare a still frame
  with animation time frozen; (e) a damaged and a burned human (overlay, brightness);
  (f) a dead monster whose sprites have `deadcolortime` > 0, after the fade; (g) silhouette rule: a lamp behind a
  human at zoom 0.6 and 0.4; (h) a husked human. Tolerance as in `world-rendering.md` §13
  (DXT5 when compression is on).

---

## 19. Decisions for the user

The behaviour quirks in §3.1, §4.3, §5.5 3b and §6.7 are reproduced as they are
(`AGENTS.md` §5: the image must match the original); they are not decisions.

- **D1. Sprite-tag file choice when several files match (§13.1).** The original takes the
  first file the OS lists, so the same mod can look different on Windows (name order) and
  Linux (directory-entry order). Vanilla has no tagged files, so only mods are affected.
  Options: (a) sort candidates by file name, ordinal (matches Windows/NTFS, the platform
  most mods are made on) — recommended; (b) follow the host OS listing like the original
  (not reproducible between machines).
  **Decided by the user (2026-12-20): sort the candidates by file name,
  case-insensitively** (closest to the NTFS directory order mod authors see on Windows;
  reproducible on every machine; visual only, no network or save impact).

---

## Ledger notes (to apply)

- `Barotrauma/BarotraumaClient/ClientSource/Characters/Limb.cs` — studying, reference:
  "Limb sprite selection, texture paths, colour pipeline, draw call order, wearable draw
  parameters and alpha clip, origin flip, limb lights, decorative states, joint bend
  inputs. (spec: docs/specs/character-rendering.md §4.1, §5, §6.7, §7)"
- `Barotrauma/BarotraumaClient/ClientSource/Characters/Animation/Ragdoll.cs` — add:
  "Per-character depth layer, limb draw order, ladder/controller depth offset, deformation
  updates. (spec: docs/specs/character-rendering.md §3.2, §4.2, §4.3, §6.10)"
- `Barotrauma/BarotraumaClient/ClientSource/Characters/Character.cs` — studying, reference:
  "Visibility check, draw entry, front overlays (hooks). (spec: docs/specs/character-rendering.md §3.2, §9, §11)"
- `Barotrauma/BarotraumaClient/ClientSource/Characters/CharacterInfo.cs` — studying,
  reference: "Head sheet cell, attachment sprites, head tint mask. (spec: docs/specs/character-rendering.md §13)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/CharacterInfo.cs` — add: "Head
  presets, [VAR] replacement, sprite tags, attachment lists and random pick order, colours.
  (spec: docs/specs/character-rendering.md §13)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Character.cs` — add: "Head
  attachments attached to the head limb. (spec: docs/specs/character-rendering.md §13.4)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Limb.cs` — add: "Hidden flags,
  alpha, scale used for drawing. (spec: docs/specs/character-rendering.md §5)"
- `Barotrauma/BarotraumaClient/ClientSource/Screens/GameScreen.cs` — add: "Character passes
  in the main scene. (spec: docs/specs/character-rendering.md §2, §3)"
- `Barotrauma/BarotraumaClient/ClientSource/Map/Lights/LightManager.cs` — add: "Limb light
  map, character silhouettes, highlight hook. (spec: docs/specs/character-rendering.md §7.2, §10)"
- `Barotrauma/BarotraumaClient/ClientSource/Physics/PhysicsBody.cs` — studying, reference:
  "Body sprite and deformable draw, collider outline in simple physics. (spec: docs/specs/character-rendering.md §3.2, §5.2, §6.2)"
- `Barotrauma/BarotraumaClient/ClientSource/Sprite/DeformableSprite.cs` and
  `Barotrauma/BarotraumaShared/SharedSource/Sprite/DeformableSprite.cs` — studying,
  reference: "Mesh grid, mirrored UVs, transform, immediate draw. (spec: docs/specs/character-rendering.md §6.1, §6.2)"
- `Barotrauma/BarotraumaClient/ClientSource/Sprite/DeformAnimations/SpriteDeformation.cs`,
  `Inflate.cs`, `CustomDeformation.cs`, `NoiseDeformation.cs`, `JointBendDeformation.cs`,
  `PositionalDeformation.cs` — studying, reference: "Deformation parameters, grids and
  combination. (spec: docs/specs/character-rendering.md §6.3–6.8)"
- `Barotrauma/BarotraumaClient/ClientSource/Sprite/ConditionalSprite.cs`,
  `Barotrauma/BarotraumaShared/SharedSource/Sprite/ConditionalSprite.cs` — studying,
  reference: "Conditional sprites on limbs. (spec: docs/specs/character-rendering.md §4.1)"
- `Barotrauma/BarotraumaClient/ClientSource/Sprite/DecorativeSprite.cs` — add: "Limb use:
  no random groups, per-tick states. (spec: docs/specs/character-rendering.md §5.8)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Wearable.cs` — add: "Wearable
  sprite attributes and defaults (hook). (spec: docs/specs/character-rendering.md §5.6)"
- `Barotrauma/BarotraumaShared/SharedSource/ProcGen/PerlinNoise.cs` — studying, reference:
  "Cached noise map and lookup. (spec: docs/specs/character-rendering.md §6.9)"
- Shaders `deformshader.fx`, `thresholdtint.fx`, `wearableclip.fx`, `solidcolor.fx` (add
  entries to `ledger/other.toml` if missing) — studying, reference: "(spec:
  docs/specs/character-rendering.md §5.4, §5.6, §6.2, §10.1)"

---

## Implementation status (Abyssal)

Implemented by an implementation agent from this spec only (ADR 0015). Code:
`abyssal-content/src/characters/appearance.rs` (limb sprite children, deformations, heads),
`abyssal/src/view/characters.rs` (visual state, draw lists), `abyssal/src/view/deform.rs`
(deformations), `abyssal-render/src/world/characters.rs` + `character_pass.rs` +
`shaders/character.wgsl` (frame textures, quads with threshold tint, meshes, silhouettes).
Debug: `play --sub <sub>`, key **H** spawns a human, **J** a crawler at the cursor.

Done:
- §3 passes: non-deformable, non-draw-last characters in the shared back-to-front batch,
  interleaved by depth with the scene's below-water sprites (`SceneLists::back_depths`;
  static sprites win ties); the deferred batch with groups (a)–(c), newest first, meshes
  drawn before the queued sprites (§3.1).
- §4.1 sprite selection without active conditionals (deformable sprite's sprite, else
  `<sprite>`; params from the deformable sprite, else the first `<sprite>`); one shared
  texture path for `<sprite>`/`<deformablesprite>`; `sourcerectscale` truncation; depth
  clamp. §4.2 layers and draw order (k = the character's index in the list when it is
  first seen), `inheritlimbdepth`.
- §5.2 transform (interpolated position and rotation, scale `limb scale × limbscale ×
  texturescale`, origin mirrored for limbs with `Dir` −1, flips incl.
  `mirrorhorizontally`/`mirrorvertically`); §5.3 colours (random colour, ragdoll colour,
  skin, dead colour timer per tick, severed fade, override colour, byte truncation);
  §5.4 threshold tint through the tint mask (mask sampled linear-wrap, base linear-clamp,
  white cutoff); §5.5 call order for the base sprite and the head's "other" wearables;
  §5.6 wearable parameters for non-item wearables (inherited source rect with
  `sheetindex`, origin, depth − d, scale flags, rotation, hair/facial hair colour).
- §6: mesh with geometric grid indexing and the mirrored UV set; inflate, custom
  (resize, reversed columns while flipped), noise (shared noise map of `abyssal-core`),
  joint bend (inputs from the current limb rotations, anchors mirrored and limits
  swapped while flipped), positional (zero); `sync` sharing; gating of §6.10; combination
  with resolution mismatch; per-tick updates only while visible.
- §9 culling (limb extent from its shape; limb lights have no range yet), §10.1
  silhouettes at zoom > 0.5 (hull ambient colour, solid batch then the deformable batch).
- §13 heads: presets (legacy tags), `[VAR]` replacement, sprite tags with decision **D1**
  (candidates sorted by file name ignoring case, the first one wins), attachment lists
  with the empty entry, one roll in the spec's draw order, head sheet cell.

Abyssal choices:
- The "unsynced stream" for head rolls, random limb colours and deformation phases is a
  Mersenne Twister seeded from the character id (deterministic per character) until
  character info and the client's unsynced stream exist.
- `usemovementsine` deformations use walk position 0 until animation exposes it.

Worn and held items (implementation agent, 2026-12-20, from §4.4, §5.5–§5.7 only):
`abyssal-content/src/prefabs/wearable.rs` (`<Wearable>` sprites with the item defaults:
source rect, origin and scale not inherited, `inheritlimbdepth` true; `limb`, `depthlimb`,
`hideotherwearables`, `canbehiddenbyotherwearables`, `canbehiddenbyitem`,
`alphaclipotherwearables`, step `sound`), `abyssal-sim` `Inventories::worn_items` (equip
order per character, `inventory.md` §6.9 wearable rule) → `CharacterSnapshot::worn` and
`held` (`sim/weapons/hold.rs`), `abyssal/src/view/characters/worn.rs` and
`limb_parts_worn` in `characters.rs`:
- §5.5 step 4 in equip order after the head's "other" wearables (`d` continues), §5.6
  source rect/origin/depth (`depthlimb` − s × worn sprites on that limb; outer clothes
  −s, bag −4·s), colour (blank × item sprite colour, alpha × its alpha), scale flags,
  rotation, flips; `hideotherwearables` (skips steps 3 and other worn sprites that can be
  hidden), `canbehiddenbyitem` (identifiers or tags of the other worn items),
  `hidewearablesoftype` of worn sprites on the limb, "hair with hat" drawn in place of
  hidden hair (§13.3 `replacewhenwearinghat` into the hair list with its empty entry,
  out of range → the hair itself).
- §5.7 `hidelimb` of worn and "other" wearables, `inherithiding` (the other limb's state
  OR'ed in).
- §4.4 held items in the character's batch at the right/left arm rules, drawn at the pose
  the simulation placed the item at (sprite mirrored with the holder's facing when the
  sprite and the prefab allow `canflipx`, item scale, prefab sprite colour). Only items
  with a placed pose are drawn: the handheld weapons (`handheld-weapons.md` status:
  approximate pose); other holdables wait for the holding spec (`animation.md` §12.2).

Abyssal assumptions (not in the spec): bare wearable texture names get the item file's
folder (`map-entity-prefabs.md` §7 counts wearables among the folder-prepending places,
§2.5 does not list them); `canbehiddenbyotherwearables` defaults to true (vanilla only
writes `false`); the slot offsets of outer clothes and bags apply to own depths too; the
item sprite colour is the prefab's `spritecolor` (runtime items have no instance colour
yet); a sprite is attached to the first limb of its type.

Not yet (hooks): non-exclusive conditional sprites (no vanilla limb has one; the exclusive ones replace the limb's look since 2026-12-22, test `the_dead_show_their_conditional_sprites`),
simple-physics collider outline (§3.2), external highlight, front overlays (§11).

Depth offsets (§4.3, 2026-12-22): `view/characters/places.rs` with `Simulation::holdings`. The tie-breaker
of an item's draw depth is not known to the character view, so "behind" adds the largest one possible
(0.00011).

Afflictions (2026-12-22): `Simulation::skin_look` (`sim/presentation.rs`) gives burns, wounds, tints and
herpes, read every 0.5 s while the character lives and is visible, and once more at its death (the
reference refreshes there too, so a corpse keeps the wounds it died of); the husk mask is joined with the tint mask into one texture
(`CharacterViews::cut_mask`). Alpha clip (§5.6): `SpriteMode::Clip` with the clipping sprite's placement
in the grid buffer. Invisible characters draw nothing but what was severed from them.

Limb lights (§7, 2026-12-22): `characters::appearance::LimbLight`,
`view/characters/limb_lights.rs`, drawn into a map of their own
(`CharacterFrame::limb_lights`). Conditionals are evaluated against the simulation
(`Simulation::limb_conditionals_hold`). The deformable glow uses the limb's own grid; for a
limb facing left the custom rows and sine are reversed as §7.2 says (`deform::combine_glow_left`,
turned over for our mirrored mesh). Not done: the fade of
the lights in the fish death animation. Highlight map (§10.3): the focused character's plain
sprites; deformable limbs are left out.

Spec questions found while implementing:
- §6.6 inflate: the formula `(c/r)·t·(2−t)` with `r = 2|c|` gave half the values of the
  old worked example §15.3. **Resolved**: the formula is right (checked against the
  reference: the direction is divided by the doubled distance, length 0.5); §15.3 was
  wrong and is corrected. The implementation now uses the formula
  (`crates/abyssal/src/view/deform.rs` `inflate_grid`, tests on the corrected §15.3).
- §6.3 vanilla counts included elements inside XML comments. **Resolved**: corrected to
  the loaded counts 253, 172, 187, 51, no `bezier`; §6.1 subdivision counts corrected too. Checked by
  `abyssal-content/tests/character_appearance_install.rs` (`--ignored`).

Tests: `abyssal-content` `characters::appearance` (parsing, heads, roll draw count),
`abyssal` `view::characters::tests` (§15.1 depths/order and second character, increment
cap, inheritance, colour pipeline, §15.1 head/beard/hair, §15.2 facing left, passes,
silhouettes, culling, deformable characters in the deferred batch), `view::deform`
(§15.3 inflate, Rx quirk, custom resize/flip, blend modes and mismatch, joint bend),
`abyssal-render` `world::characters` (interleaving), WGSL validation of `character.wgsl`.
Screenshot parity with the original (§18) is still to do.
