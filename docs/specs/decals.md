# Hull decals (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the decal prefabs
loaded from the install's decal files, the events that put decals into rooms (blood,
burns, explosions, splatters), how a decal is placed and clipped inside its hull, sprite
and scale selection, colour and the fade timers, the per-hull limit, cleaning with the
sprayer, the draw order in `world-rendering.md` terms, saving with the submarine, and the
network messages (fields and timing only; byte layout is the hull serializer's job).
The grime sprites that live in the same file are loaded here; they draw painted and dirty
walls (§12).

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been compared with the running game yet (§15 says how).

Related: `fire.md` (§4.2 step 11, §4.4, §7, §10 burn decals), `attacks-and-explosions.md`
(§7 `decal`/`decalsize`, §9.1 step 1), `character-health.md` (§5.5 step 4 hit blood,
§8.3 bleeding particles), `ragdoll.md` (§9.5 severing), `particles.md` (collision
callback), `hull-water.md` (§3 step 5, §12 hull events), `game-loop.md` (§3.1 step 2 and
step 5), `world-rendering.md` (§3.2 step 6, §8.4), `map-entity-prefabs.md` (§2 sprite
element, §5.1 back-to-front sorting), `submarine-format.md` (§3.4 hull children),
`content-packages.md` (§5.2 overrides, §6 errors), `afflictions.md` (§1.3 uint
identifier), `random.md` (§3.1 streams, §3.3 helpers), `signals.md` (§15.2 float text),
`xml-reading.md` (§4 attribute values).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`L/` = `Libraries/`.

## Sources

- `S/Decals/DecalPrefab.cs` (prefab attributes, sprite list)
- `S/Decals/DecalManager.cs` (file loading, `<grime>` entries, overrides, creation by
  identifier)
- `S/Decals/Decal.cs` (placement, clipping, affected background sections, fade timer,
  alpha, cleaning, world position)
- `C/Decals/Decal.cs` (draw call)
- `S/ContentManagement/ContentFile/DecalsFile.cs` (content type `Decals`)
- `S/Map/Hull.cs` (`MaxDecalsPerHull`, `AddDecal` both overloads, decal update and
  removal in `Update`, `CleanSection`, `CleanAllSections`, `GetBackgroundSectionsViaContaining`,
  `CreateBackgroundSections`, `BackgroundSection` grime sprite choice, `Load`/`Save` of
  `<decal>` children)
- `C/Map/Hull.cs` (`DrawBelowWater`, `IsVisible`, `DrawDecals`, `Draw`, remote decal
  application, client decal event write/read, pending decal updates)
- `V/Map/Hull.cs` (decal event throttling, server decal event write/read)
- `S/Map/HullEventData.cs` (event types)
- `S/Map/FireSource.cs` (burn decal creation, fade refresh, `StopFadeIn` on removal,
  merging) — rules owned by `fire.md` §10
- `S/Map/Explosion.cs` (`decal`, `decalsize`, creation in `Explode`)
- `S/Characters/Limb.cs` (`AddDamage`: blood decal from bleeding damage)
- `S/Characters/Animation/Ragdoll.cs` (`SeverLimbJoint`: blood decal)
- `C/Characters/Health/CharacterHealth.cs` (bleeding particles that leave decals)
- `S/Characters/Params/CharacterParams.cs` (`BloodDecal`, default `blood`)
- `C/Items/Components/Holdable/Sprayer.cs`, `S/Items/Components/Holdable/Sprayer.cs`
  (cleaning caller, `CleanStrength`)
- `S/DebugConsole.cs` (`cleanhulls`)
- `C/Screens/GameScreen.cs`, `C/Map/Submarine.cs` (`DrawBack`, `DrawPaintedColors`)
- `S/Networking/Primitives/Message/Message.cs` (ranged float writing, for §10.4)
- `L/XNATypes/Color.cs` (colour × float multiplies alpha only)
- Install data: `Content/ContentPackages/Vanilla.xml` (`<Decals
  file="Content/Particles/DecalPrefabs.xml"/>`), `Content/Particles/DecalPrefabs.xml`,
  `Content/Characters/**` (`BloodDecal`), item, affliction and event files with
  `<Explosion decal=…>`, the 301 `.sub` files under `Content/` (no `<decal>` children).

## 1. Terms, coordinates, units

- World and submarine-local coordinates are pixels, **Y up**. A hull rect is stored as
  (left `L`, **top** `T`, width `W`, height `Hh`) in submarine-local space; its bottom is
  `T − Hh`. The hull's **world rect** location is (`L` + sub.x, `T` + sub.y) with the
  submarine's simulated position; the **draw** location uses the submarine's
  interpolated draw position (`game-loop.md`, `world-rendering.md` §1.4). Hulls outside
  any submarine use sub = (0, 0).
- **Hull-relative** coordinates: relative to the hull's top-left corner, Y up, so points
  inside the hull have `−Hh ≤ y ≤ 0`.
- `trunc` = conversion of a float to an integer toward zero (C# `(int)`), **not** floor;
  it matters for negative values. `div` = integer division truncating toward zero.
- Times are seconds of simulation; decal timers advance by the hull update's `dt`.
- **[authority]** = single player or server; **[client]** = a multiplayer client;
  **[draw]** = client-side drawing (single player included).

## 2. Constants

| Name | Value | Use |
|---|---|---|
| Max decals per hull | 10 | §5.1; also the range of the network count (§10) |
| Removal alpha threshold | 0.001 | base alpha ≤ this → removed (§6.3), skipped by cleaning (§8) |
| Background section size | 16 px | §4.6 (owned by hull background sections, §12) |
| First decal depth | 1.0 | §9 |
| Depth step per decal | 0.000001 | §9 |
| Clean size divisor | 10 000 | §8 |
| Clean size modifier clamp | [1, 25] | §8 |
| `cleanhulls` clean value | −100 | §8.2 |
| Server decal event interval | 0.5 s (hull update interval) | §10.2 |
| Client decal edit send delay | 0.2 s | §10.3 |
| Hull update distance | 20 000 px | §10.2 (`hull-water.md` §12) |
| Fire burn decal identifier | `burnt` | `fire.md` §10 |
| Prefab defaults | colour white, scale 1, lifetime 10 s, fade-out 1 s, fade-in 0 s | §3.2 |

## 3. Decal prefabs (content type `Decals`)

### 3.1 The file

A content package lists decal files with `<Decals file="…"/>`. The type is optional in a
core package and, like every type not marked otherwise, multiplayer-synced and hashed
(`content-packages.md` §2.1, `content-hash.md`). Vanilla has one:
`Content/Particles/DecalPrefabs.xml`.

Loading one file (derived):

1. Read the XML document; unreadable → nothing from this file (the XML loader reports it).
2. Let `M` be the root element. If the root's name is `Override` (case-insensitive), `M`
   becomes the root's **first child element** and every prefab of the file is loaded as
   an override. The root's own name is otherwise never checked (vanilla: `<prefabs>`).
3. A grime counter `g` starts at 0.
4. For each child element `E` of `M`, in document order (comments are not elements):
   - If `E` is named `Override` (case-insensitive), the entry is `E`'s **first child
     element** and it is an override; else the entry is `E` itself, an override only if
     step 2 said so. Other children of an `<Override>` child are ignored.
   - Entry named `grime` (case-insensitive) → **grime sprite** number `g` (§3.4);
     `g += 1`.
   - Any other name → a **decal prefab** whose identifier is the entry's element name
     (identifier rules of `xml-reading.md` §4.8: case-insensitive).
5. Prefabs are added to the shared decal prefab collection with the override rules of
   `content-packages.md` §5.2: a second non-override definition of the same identifier
   from any package is an error that fails that package (§6.3 there).

Consequences to reproduce:

- `<Override><prefabs>…</prefabs></Override>` overrides everything inside `prefabs`.
  `<Override><blood>…</blood><burnt>…</burnt></Override>` takes `blood` as the container:
  its `<sprite>` children become decal prefabs named `sprite` (with no sprites, §3.3), and
  `burnt` is ignored. Derived; this is the original's behaviour, not an Abyssal error.
- A wrapped entry `<Override><a/><b/></Override>` inside the container overrides only `a`.

### 3.2 Decal prefab attributes

All attribute names case-insensitive (`xml-reading.md` §4). Values as in the install.

| Attribute | Type | Default | Rule |
|---|---|---|---|
| `color` | colour | white `255,255,255,255` | initial decal colour (§6.4) |
| `scale` | float | 1 | default for both scale bounds |
| `minscale` | float | `scale` | lower bound of the random scale factor |
| `maxscale` | float | `scale` | upper bound |
| `lifetime` | float | 10 | seconds until the decal is removed (§6.3) |
| `fadeouttime` | float | 1 | stored as `min(lifetime, value)` |
| `fadeintime` | float | 0 | stored as `min(lifetime − fade-out, value)` (fade-out already clamped) |

No other attributes are read. Children named `sprite` (case-insensitive) become the
prefab's **sprite list** in document order, parsed with the common sprite rules
(`map-entity-prefabs.md` §2: `texture`, `sourcerect`, `sheetindex`, `size`, …; the
`origin` and `depth` attributes are parsed but decals ignore them, §9). Other children are
ignored.

**Texture path:** the `texture` value goes through the content path rules only
(`content-packages.md` §4: `%ModDir%`, working-directory relative, case correction). **No
folder is prepended**, not even for a bare file name: decal and grime sprites are built
with an empty folder, like the "everything else" group of `map-entity-prefabs.md` §2.5. A
bare name therefore resolves against the game folder (usually a missing file). Vanilla
always uses full `Content/...` paths. Decal sprites are not lazily loaded: the client
reads the texture when the prefab is loaded, and a dedicated server reads no texture.

A sprite's **size** `(sw, sh)` = source-rect size × the sprite's `size` attribute
(default 1,1, so normally the source size); its **source rect** `(sx, sy, sW, sH)` is the
rect itself. Clipping (§4.4) mixes the two: offsets are taken from `size`, the shrunken
width and height from the source rect. Identical for every vanilla decal sprite.

Each prefab also has the 32-bit network **uint identifier** of `afflictions.md` §1.3 (MD5
fold of the lower-cased identifier, collision increment, overrides keep the overridden
prefab's key); it is used only on the wire (§10).

### 3.3 Prefab edge cases

- A prefab with **no sprites** loads without error. Creating a decal from it draws a
  sprite index in [0, 0) and then indexes an empty list: the original throws (an unhandled
  exception in the caller's update). Abyssal: report a content warning when such a prefab
  is loaded and make creation return "no decal" (§5.1). Never panic.
- `minscale > maxscale`: the factor is drawn with the `Range(min, max)` formula of
  `random.md` §3.3 as is; the result lies between the two values. No error.
- `lifetime ≤ 0`: the timer starts at 0 ≥ lifetime, so the authority removes the decal
  on its first update (§6.3); it may be drawn once. Derived, not seen in data.

### 3.4 Grime sprites

Each `<grime>` entry is one sprite (common sprite rules) registered under the identifier
`GrimeSprite<g>` (g = its index among the file's grime entries, from 0). They obey the
same override and duplicate rules as decal prefabs, keyed by that identifier, so a mod
file with non-override `<grime>` entries collides with vanilla's `GrimeSprite0…` and
fails its package; an override file replaces vanilla grime sprites by index.

**Grime sprite count** `G` = (largest index among loaded grime sprites) + 1, recomputed
when sprites are added or removed. Hull background section number `i` uses the grime
sprite `GrimeSprite<i mod G>` **[draw]** (§12). With `G = 0` (all grime removed by a
mod) the original divides by zero when a hull is created on a client; Abyssal reports a
content error and draws painted sections as plain rectangles (the original's fallback for
a section without a grime sprite).

### 3.5 Vanilla data (1.15.40.0)

`Content/Particles/DecalPrefabs.xml`, root `<prefabs>`: 16 `<grime>` entries
(`Content/Particles/GrimeSheet.png`, 32 × 32 cells of a 4 × 4 sheet, origin 0.5,0.5) and
12 decal prefabs:

| Identifier | Colour (RGBA) | Lifetime | Fade-in | Fade-out | Scale min–max | Sprites (texture, source rect) |
|---|---|---|---|---|---|---|
| `blood` | 102,0,0,255 | 6000 | 0 | 20 | 1.0–1.5 | 3 × `ParticleAtlas.png`: 256,128,128,128; 256,254,128,128; 384,128,128,128 |
| `blackblood` | 0,0,0,255 | 6000 | 0 | 20 | 1.0–1.5 | same 3 sprites as `blood` |
| `explosion` | 255,255,255,255 | 1 000 000 | 0 | 20 | 0.9–1.1 | `explosiondecal.png` 0,0,512,512 |
| `burnt` | 255,255,255,255 | 1 000 000 | 30 | 30 | 0.9–1.1 | `burnt.png` 0,0,512,512 |
| `fruitsplatter1` | 128,63,0,255 | 6000 | 0 | 30 | 1–1 | 2 × `GrowablePlants_Temp.png`: 672,416,192,192; 672,160,192,192 |
| `fruitsplatter_red` | 128,0,0,230 | 6000 | 0 | 30 | 1–1 | same 2 |
| `fruitsplatter_green` | 0,255,0,230 | 6000 | 0 | 30 | 1–1 | same 2 |
| `fruitsplatter_blue` | 0,0,128,230 | 6000 | 0 | 30 | 1–1 | same 2 |
| `fruitsplatter_black` | 0,0,0,230 | 6000 | 0 | 30 | 1–1 | same 2 |
| `fruitsplatter_white` | 128,128,128,230 | 6000 | 0 | 30 | 1–1 | same 2 |
| `fruitsplatter_brown` | 42,29,20,230 | 6000 | 0 | 30 | 1–1 | same 2 |
| `vomitsplatter` | 255,255,255,200 | 6000 | 0.05 | 30 | 0.9–1.2 | `vomitdecal.png` 16,16,96,96 |
| `oilyspatter` | 215,161,3,255 | 1 000 000 | 0.25 | 30 | 0.4–0.6 | `explosiondecal.png` 0,0,512,512 |

(Texture paths are under `Content/Particles/` except the fruit atlas under
`Content/Items/Gardening/`.) `oilyspatter` is referenced by nothing in vanilla.

Who names them in vanilla data: `BloodDecal` of character files — `blood` 28×,
`blackblood` 12×, empty 9× (the attribute default is `blood`); `<Explosion decal=…>` —
`explosion` 41×, `fruitsplatter*` 10× (plant products, tools), `vomitsplatter` 2×
(`Afflictions.xml`, vomiting), `blood` 1× (`plantproducts.xml`), empty 1×. `decalsize`
values in data: 0.25 … 3.0.

Not hull decals: elements named `decal` in `StructurePrefabsWrecked.xml` and
`AbandonedOutpostDecals.xml` are **item/structure prefabs** whose element name happens
to be `decal` (`map-entity-prefabs.md` §1.2) and have nothing to do with this spec.

## 4. Creating a decal

### 4.1 Inputs

`AddDecal(prefab, world point P, scale a, network flag, multiply = true, sprite index k = none)`
where the prefab is given by identifier or by uint identifier (§10).

### 4.2 Admission (in this order)

1. **[client]** If the network flag is false, return "no decal" (clients only create
   decals the server told them about, saved decals, and their own local blood splatter,
   §7.4).
2. **Uint variant only**: find the prefab with that uint identifier; none → console error
   "could not find a decal prefab with the UInt identifier …", return "no decal".
3. If the hull already has 10 decals, return "no decal". Nothing is replaced; the oldest
   decal is **not** evicted.
4. Find the prefab by identifier; none → console error "Decal prefab … not found!",
   return "no decal".
5. Construct the decal (§4.3–4.6).
6. **[server]** Create a hull decal event immediately (not throttled, §10.2).
7. Append the decal to the hull's decal list (list order = creation order, except that a
   network application rebuilds it, §10.2).

### 4.3 Scale, sprite, colour

Draws use the **unsynced** stream (`random.md` §3.1), in this order:

1. If `multiply`: `s = a × Range(minscale, maxscale)` (float range helper). Else `s = a`.
2. Sprite index: `k` if given, else `Range(0, sprite count)` (int helper, upper bound
   exclusive). The sprite is the prefab's `k`-th.
3. Colour = prefab `color`; base alpha = 1; fade timer = 0; "cleaned" = false.

### 4.4 Placement and clipping

All arithmetic in 32-bit float unless marked integer; `(sw, sh)` and `(sx, sy, sW, sH)`
from §3.2.

1. **Centre** `c` = P − (hull world-rect location), hull-relative (uses the simulated
   submarine position). `c` is stored twice: as the **centre position** (network, §10)
   and as the **unclamped position** (saving, §11). Neither is ever clamped: a centre
   outside the hull is allowed.
2. Sub-local centre `q = c + (L, T)`.
3. Integer draw rect (Y-up, `y0` is the top):
   `x0 = trunc(q.x − sw / 2 × s)`, `y0 = trunc(q.y + sh / 2 × s)`,
   `w0 = trunc(sw × s)`, `h0 = trunc(sh × s)`.
4. Integer overflow past each hull edge, never negative:
   `oL = max(L − x0, 0)`, `oT = max(y0 − T, 0)`,
   `oR = max((x0 + w0) − (L + W), 0)`, `oB = max((T − Hh) − (y0 − h0), 0)`.
5. **Clipped source rect** (integers):
   `(sx + trunc(oL / s), sy + trunc(oT / s), sW − trunc((oL + oR) / s), sH − trunc((oT + oB) / s))`.
6. **Visible top-left** `p` (hull-relative, float):
   `p.x = c.x − sw / 2 × s + oL`, `p.y = c.y + sh / 2 × s − oT`.
7. Affected background sections (§4.6).

A decal entirely outside its hull (possible: blood uses the character's current hull but
the limb's position, §7.2) gets a clipped width or height ≤ 0 (§14).

### 4.5 World position (read by fires)

World position = (`p.x + cW / 2 × s`, `p.y + cH / 2 × s`) + (L, T) + submarine **draw**
position, with `(cW, cH)` the clipped source size (integers halved as floats). X is the
horizontal centre of the visible part (`fire.md` §10). Y is the visible part's top edge
**plus** half its height, i.e. above the decal in Y-up terms (not its centre); only X is
ever read, so this needs no reproduction beyond X. Abyssal may use the simulated
submarine position here (`fire.md` §10 already allows it).

### 4.6 Affected background sections

The hull's background sections are 16 × 16 cells: `cols = W div 16`, `rows = Hh div 16`,
section index = column + row × cols, rows counted downward from the top
(`submarine-format.md` §3.4 step 6). A hull with `cols = 0` or `rows = 0` has none and its
decals cannot be cleaned.

Query rect (integers): left `X = trunc(p.x)`, width `w0`, bottom edge `B = trunc(p.y)`,
top edge `B − h0` (the unclipped size, starting at the clipped left edge):

- `xMin = max(X div 16, 0)`; if `xMin ≥ cols` → none.
- `xMax = min((X + w0) div 16, cols − 1)`; if `xMax < 0` → none.
- `yMin = max((−B) div 16, 0)`; if `yMin ≥ rows` → none.
- `yMax = min((h0 − B) div 16, rows − 1)`; if `yMax < 0` → none.
- Affected = every section with column in [xMin, xMax] and row in [yMin, yMax].

The set is computed once at creation and never updated.

## 5. Limits and order

### 5.1 Per hull

At most **10** decals per hull, enforced only at creation (§4.2 step 3). Burn decals
count like any other. A full hull silently refuses new decals of every kind (blood,
explosions, burns, loaded ones, network ones are rebuilt from a cleared list so they fit).

### 5.2 Fires keep references

A fire keeps its own ordered list of the burn decals it created (`fire.md` §10). If such a
decal is removed from the hull (cleaned to the threshold, or a client rebuild) the fire
still holds it: it keeps refreshing it and uses its world X for spacing, so no new burn
decal is placed where the removed one was while that fire lives. Reproduce.

## 6. Fade and lifetime

### 6.1 Timer

- Per hull update (`game-loop.md` §3.1 step 5, after the hull's fires), every decal of
  the hull: timer += dt (no clamp here; on a client the timer can exceed the lifetime).
- Assigning the timer (save load, blood splatter, fire refresh) clamps it to
  [0, lifetime].
- **Refresh** (fire): timer := given value (no clamp); "cleaned" := false.
- **Stop fade-in** (fire removal): colour alpha channel := `trunc(A × current alpha)`
  clamped to [0, 255] (§6.4, the RGB channels untouched); timer := fade-in time.

### 6.2 Alpha

With base alpha `b` (clamped to [0, 1] whenever set), timer `t`, prefab fade-in `fi`,
fade-out `fo`, lifetime `lt`:

1. If `t < fi` and not cleaned: alpha = `b × t / fi`.
2. Else if cleaned, or `t > lt − fo`: alpha = `b × min((lt − t) / fo, 1)`.
3. Else alpha = `b`.

Case 2 for a cleaned decal is usually just `b` (the min caps at 1). Alpha can be negative
on a client whose timer ran past the lifetime (§10.2); it draws as transparent (§6.4).
`fo = 0` happens only with `fadeouttime="0"` or `lifetime = 0`: case 2 then divides by
zero (→ −∞ once `t > lt`), drawing transparent; the authority removes the decal at
`t ≥ lt` anyway (§6.3), so at most one frame is affected.

### 6.3 Removal **[authority]**

After advancing the timers, decals are scanned from last to first; a decal is removed
when `timer ≥ lifetime` or `base alpha ≤ 0.001`. **[server]** Any removal marks the hull
"decal update pending" (§10.2). Clients never remove decals by themselves.

### 6.4 Colour

Draw colour = the decal's colour with only its alpha channel scaled: `(R, G, B,
clamp(trunc(A × alpha), 0, 255))`. The original's colour-times-float operator scales
alpha only (`L/XNATypes/Color.cs`); RGB are never darkened. Blending is non-premultiplied
(`map-entity-prefabs.md` §2.6), so the effect is plain transparency.

## 7. Who creates decals (callers)

The rules of when are owned by the caller's spec; this table fixes what they pass.

| Caller | Where | Prefab | Point | Scale `a` | Multiply | Network flag | Side |
|---|---|---|---|---|---|---|---|
| Limb hit with bleeding | `character-health.md` §5.5 step 4 (`Limb.AddDamage`) | character `BloodDecal` (skip if empty) | limb world position | `clamp(clamp(B / 5, 0.1, 1), 0.5, 1)` = `clamp(B / 5, 0.5, 1)` | yes | false | authority |
| Limb severed | `ragdoll.md` §9.5 step 5 | `BloodDecal` (skip if empty or "disable sever effects", §7.5) | midpoint of the two limbs' world positions | `clamp(min(mass A, mass B), 0.5, 2)` | yes | false | authority |
| Bleeding particle hits something | `character-health.md` §8.3 | `BloodDecal` (non-empty, in air, probability 0.05 per particle) | collision point (`particles.md` collision callback) | `Range(1, 2)` (unsynced, drawn when the particle hits) | yes | **true** | [draw] side only, §7.4 |
| Explosion | `attacks-and-explosions.md` §9.1 step 1 | `decal` (skip if empty or `decalsize` ≤ 0) | explosion point | `decalsize` | yes | false | authority |
| Fire wider than 256 px | `fire.md` §10 | `burnt` | §10 there | 1 | yes | false | authority |
| Save / sub load | §11 | `id` | §11 | `scale` | **no** | true | all |
| Server decal event | §10.2 | uint id | §10.2 | received | **no** (sprite index given) | true | client |

`B` = sum of the vitality decreases of the bleeding afflictions in the attack result
(`afflictions.md` §3.4, evaluated with the character's health), only when the character
can bleed and `B > 0`, and only if the character has a current hull. The inner clamp
(0.1) never matters.

### 7.1 Hull lookup

- Limb hit, severing, bleeding particles: the character's **current hull** (no lookup by
  position) — the decal may be centred outside that hull and is clipped to it.
- Explosion: the hull containing the explosion point (`Hull.FindHull` without a guess);
  outside every hull → no decal.
- Fire: the fire's hull.
- Particle collision: the hull the particle system reports with the collision (none → no
  decal).

### 7.2 Blood decal sizes

Final scale = `a × Range(1.0, 1.5)` for `blood`/`blackblood`; on a 128 × 128 sprite:
limb hit 64–192 px wide (a from 0.5 to 1), severing 64–384 px, particle splatter 128–384 px.

### 7.3 Burn decals

Fade-in 30 s and fade-out 30 s, lifetime 1 000 000 s (≈ 11.6 days: effectively
permanent). While the fire lives it refreshes each of its decals every fire update with
timer := `min(timer, fade-in)`, so the decal finishes fading in (30 s) and then stays at
full alpha. When the fire is removed — including when it is **merged** into another fire,
which then takes over its decals (`fire.md` §7) — each of its decals gets "stop fade-in"
(§6.1): a decal still fading in keeps its current alpha baked into the colour for good,
and its timer jumps to 30. Base alpha is multiplied in twice for such a decal (once baked,
once live) — reproduce.

### 7.4 Client-side blood splatter

The bleeding-particle callback creates the decal with the network flag **true**, so it is
admitted on a multiplayer client and in single player, then sets the timer to
`lifetime − 2 × fade-out` (blood: 5960 s): it shows at full alpha for 20 s, fades out over
20 s, and in single player is removed at 6000 s. On a multiplayer client it is local only
(never sent to the server), cannot be removed locally (§6.3) and stays as an invisible
entry (alpha ≤ 0) taking one of the 10 slots until the next server decal event rebuilds
the list (§10.2).

The callback passes the particle's position in the particle system's hidden frame as if it were a
world position (reference), so inside a submarine the decal lands far outside the hull: it is never
seen and only takes one of the ten slots. **UNVERIFIED** in the running game (bleed onto a floor and
look for small stains that are not from hits). Abyssal makes none.

### 7.5 When severing makes no blood

"Disable sever effects" is an input of the joint break (`ragdoll.md` §9.5), false by
default. It is **true** only when a break restores a state instead of happening now:

| Route | Flag |
|---|---|
| Severance attempt from attacks, explosions, status effects (`prosthetics.md` §2.1–2.2), monster eating (`animation.md` §16.8), crush by the sub body, the console command | false → blood decal |
| Restoring severed joints when a character's health is loaded from a save (`character-health.md` load) | true |
| A husk copying the severed joints of the character it turns from (husk transformation) | true |
| Removing a worn prosthesis re-severs the joints of its limb (`prosthetics.md` §5.5) | true |
| **[client]** Applying a server character status with severing data: the flag is read from the message (`character-health.md` §16, the "disable sever effects" bool) | as received |

The bool is written only in a status event that carries severing data. The event a
break sends (`ragdoll.md` §9.5 step 7) carries that break's own flag: false for a live
severance, so clients run the gibs, sound and hint, and attempt a local blood decal that
their admission gate refuses (§4.2 step 1); the decal itself reaches them through the hull
decal event. The revival event sends true. On the authority, therefore, every severance
that happens during play makes a blood decal; only the three restore routes skip it.

## 8. Cleaning

### 8.1 Cleaning one background section

`CleanSection(section, v, update)` with `v < 0` (an amount of cleaning):

1. For each decal of the hull, in list order:
   - skip if base alpha ≤ 0.001 (it is about to be removed; avoids index desync);
   - if the decal's affected set (§4.6) contains the section: **clean** it (below); the
     hull notes that decals were cleaned; **[server]** "decal update pending";
     **[client]** the decal is queued for a client decal event and the hull's network
     update is flagged (§10.3).
2. Then the section itself is cleaned (background section colour strength; §12), unless
   its colour strength is 0 and no decal was cleaned.

**Clean a decal by `v`**: "cleaned" := true;
`m = clamp(sw × sh × s / 10 000, 1, 25)` (note: scale **not** squared);
base alpha := `clamp(b − (−v) / m, 0, 1)`.

A decal overlapping several cleaned sections is cleaned once per section per call. Once
"cleaned", its alpha uses case 2 of §6.2, so a fade-in still in progress ends at once
(burn decals of a living fire are reset to "not cleaned" by the fire's refresh).

### 8.2 Callers

- **Sprayer** (§8.3) **[draw-side; the controlled character only]**: with a liquid whose
  paint colour has alpha 0 or that has none (vanilla: ethanol, alpha 0), per use tick it cleans each targeted section with
  `v = −CleanStrength / (targeted section count) × dt`. Vanilla `sprayer`:
  `cleanstrength = 50` (component default 10), `range = 300`. Remote players' sprayers
  never clean locally; the server never runs this.
- **`cleanhulls`** console command: every section of every hull with `v = −100`.

So in single player cleaning happens locally; in multiplayer the cleaning client sends the
new base alphas (§10.3) and the server accepts them only from a client whose character
holds a sprayer.

### 8.3 The sprayer: what it hits **[client, controlled character]**

The component is a ranged weapon that needs `Aim`; its use always succeeds, so its `OnUse`
effects (the liquid is used up) and sound run whether or not a wall is hit. While aiming:

1. The segment from the shoulder to the barrel (`barrelpos`) must be free of items that
   block and of walls; so must the one from the barrel to the cursor (open and broken doors
   let it through). The cursor must be within `range` px of the barrel.
2. The hull is the first one in hull order that contains the cursor; its background
   section (16 px, §4.6) under the cursor is the target, plus the neighbours of the chosen
   size: 1 section, 2 × 2 (right and down), or 3 × 3 (around it, the default). Neighbours
   outside the hull are left out. The previous and next fire mode keys change the size.
3. The strength is divided by the number of sections. Cleaning: §8.1. Painting: the
   sections' colour moves toward the paint's (`spraystrength`).

## 9. Drawing **[draw]**

### 9.1 Pass and depth

- A hull takes part in the back ("below water") entity pass only while it has at least
  one decal or ballast flora. Culling: a hull with a ballast flora is **always** visible (never
  culled, `ballast-flora.md` §16.1); otherwise it is visible when its rect intersects the
  view (decals never extend outside the hull rect, §4.4).
- Decals are drawn in **step 6 of `world-rendering.md` §3.2** (main scene, one
  back-to-front non-premultiplied batch, camera transform) by the hull's back-pass draw
  (outside the sub editor; the editor never draws decals), after its ballast flora.
- Depth: the hull's first decal (list order) gets 1.0, each following one 0.000001 less.
  1.0 is behind every other sprite of that batch (entity depths are normally ≤ 0.999
  plus tie breakers < 0.0002, `map-entity-prefabs.md` §5.2), so decals lie on the hull background
  behind items, structures of depth < 0.9, background sprites drawn again in this batch
  and characters; the hull **painted colours / grime** (depth 0.8) are drawn **over**
  them. Within a hull newer decals are in front. Decals of different hulls tie
  (unstable sort, `map-entity-prefabs.md` §5.1); hulls do not overlap in practice.
- Because they are in `scene`, decals are lit by the light map (step 13), seen through
  hull water with distortion (step 9) and hidden by the LOS overlay like other back
  entities.

### 9.2 The quad

- Texture: the decal sprite's texture; nothing is drawn if the texture is missing.
- Source: the clipped source rect (§4.4 step 5).
- Position: world top-left = `p + (L, T) + submarine draw position`, Y flipped for the
  screen; **origin (0, 0)** — the sprite's `origin` attribute is ignored; rotation 0; no
  flip; uniform scale `s`. The quad covers `cW × s` by `cH × s` px, extending downward
  (Y up) from the top-left.
- Colour: §6.4.

## 10. Network (hooks; fields and timing only)

### 10.1 Event types

Hull events carry an event type (status, background sections, **decal**, ballast flora;
`hull-water.md` §12). The serializer itself belongs to the hull network spec; the fields
below are what this spec defines.

### 10.2 Server → client: full decal list **[server]**

Created (a) immediately by every successful `AddDecal` on the server, and (b) from the
hull's server update when "decal update pending" is set (removal §6.3, cleaning §8,
an accepted client edit §10.3) and at least 0.5 s passed since the last throttled decal
event. The throttle timer only runs, and the throttled event is only created, while some
client's character or spectator position is within 20 000 px of the hull; the pending
flag stays set until then (`hull-water.md` §12, `game-loop.md` §3.1 step 2).

Content, written when the event is sent (state at send time):

- count: ranged integer 0…10;
- per decal in list order: prefab uint identifier (32 bits); sprite index (byte);
  normalised centre X = clamp(`c.x / W`, 0, 1) and Y = clamp((`c.y + Hh`) / `Hh`, 0, 1)
  as 8-bit ranged floats over [0, 1]; scale as a **12-bit** ranged float over [0, 2];
  base alpha as an 8-bit ranged float over [0, 1].

Client application:

- Reading: count 0 clears the hull's decals at once; otherwise the entries are stored as
  pending (replacing older pending ones).
- They are applied immediately unless the hull is in its 0.5 s "server update delay"
  (`hull-water.md` §12; set when the client edited the hull, e.g. by cleaning), in which
  case they wait for the delay to run out. Applying: clear all decals; for each entry,
  centre = (`lerp(L, L + W, x)`, `lerp(T − Hh, T, y)`) + submarine simulated position,
  `AddDecal` by uint id with that point, the received scale, multiply **off**, the
  received sprite index, network flag true; then base alpha := received. New decals
  start with timer 0 (so fade-ins restart and the lifetime counts from the rebuild).
- An unknown uint id: console error, no decal; the original then dereferences the
  missing decal and throws. Abyssal: skip the entry.

Consequences to reproduce: clients rebuild every decal of the hull on each event (their
fade-ins restart); a client's timer may run past the lifetime without removal; a burn
decal on a client is not refreshed by its fire (clients have no burn lists) and, with
lifetime 1e6 s, never fades in practice.

Ranged float encoding: value → `trunc((2^bits − 1) × (v − min) / (max − min))` written in
`bits` bits **without clamping** (`S/Networking/Primitives/Message/Message.cs`); only the
low bits survive, so a scale above 2 wraps (e.g. 3.3 → 6756 → low 12 bits 2661 → read as
1.2996). Scales above 2 occur in vanilla (`decalsize` 2.0 × up to 1.1, 3.0 × 0.9–1.1,
severing up to 2 × 1.5). The byte-parity test of the hull serializer must cover this.

### 10.3 Client → server: cleaned alpha **[client]**

Queued per cleaned decal (§8.1). In the client's hull update, while its network update
flag is set, a 0.2 s timer runs; past it, one decal event per queued decal is created
(the queue is then cleared; status events are not sent in the same round when decal or
section updates were pending). Content: the decal's current index in the hull list (byte;
255 if no longer present) and its base alpha (8-bit ranged float over [0, 1]). Server:
ignore if the index ≥ decal count; apply the alpha only if the sender's character exists,
"allows input" and holds an item with a sprayer component; in every in-range case set
"decal update pending" (which re-broadcasts the full list, correcting a refused edit).

### 10.4 Uint identifiers

Both directions identify prefabs by uint identifier (§3.2). Decal files are synced
content, so server and clients load the same prefabs and the ids match; the collision
increment depends on load order and is compatibility-critical (`AGENTS.md` §5.2). An
unmatched id is reported (§10.2).

## 11. Saving with the submarine

### 11.1 Writing

Each hull writes one child per decal, in list order, after `backgroundsections` and
before ballast flora (`submarine-format.md` §3.4):

`<decal id="<prefab identifier>" pos="<c.x>,<c.y>" scale="<s>" timer="<timer>" alpha="<base alpha>"/>`

- `pos` = the unclamped hull-relative centre `c` (§4.4 step 1), two float texts joined by
  `,`; `scale` = the final scale (prefab random factor already applied); `timer` = the
  current fade timer (may exceed the lifetime on a client; the authority never saves one
  that does because it would have removed it); `alpha` = base alpha. All numbers are float
  text (`signals.md` §15.2). Colour, sprite index and "cleaned" are **not** saved.
- The identifier is written as the prefab's identifier (as loaded, element-name case).

### 11.2 Reading

For each `<decal>` child of a `Hull` (name case-insensitive), in order:
`id` (identifier, default empty), `pos` (vector, default 0,0), `scale` (default 1),
`timer` (default 1), `alpha` (default 1). Then `AddDecal(id, pos + hull world-rect
location, scale, network flag true, multiply off, no sprite index)`; if a decal was made,
timer := `timer` (clamped to [0, lifetime], §6.1) and base alpha := `alpha` (clamped).

- The sprite variant is **re-drawn** at random on every load (unsynced), so a multi-sprite
  decal (blood, fruit splatter) may change shape across save/load. Reproduce.
- The colour is the prefab's again: a burn decal whose alpha was baked by "stop fade-in"
  (§7.3) comes back at full colour alpha.
- "Cleaned" is lost: a partly cleaned decal still in its fade-in fades in again from the
  saved timer.
- Unknown `id` → console error, element skipped; the 11th and later decals are refused by
  the limit. **[server]** each loaded decal creates a decal event (§10.2 (a)).
- Fires are not saved (`fire.md` §13.3), so loaded burn decals belong to no fire.

Vanilla `.sub` files contain **no** `<decal>` children (checked: all 301 under
`Content/`); decals appear in campaign saves and in subs saved by players mid-round.

### 11.3 Abyssal save policy

- Round-trip (`AGENTS.md` §5.1): a `<decal>` with an unknown prefab id is unknown content:
  keep the element verbatim and write it back after the live decals of that hull (the
  original would drop it). Unknown attributes on a known `<decal>` are kept and written
  back on the decal they came with.
- Decals refused by the limit are dropped, as the original does (behavioural refusal,
  not unknown content).

## 12. Background sections: paint and dirt

### 12.1 Cells

The back wall of a hull is divided into cells of 16 × 16 px, `floor(W / 16)` ×
`floor(H / 16)`, numbered row by row from the top left. A cell has a colour and a strength
0 … 0.7. Cell (c, r) has two noise values from the tabulated noise (`perlin-noise.md` §3),
with x = 16 c / 1000 and y = −16 r / 1000: `n1 = noise(x, y)`, `n2 = noise(y + 0.5,
x + 0.5)`. Its first colour is that of **dirt**: from (10, 10, 10, 100) to (54, 57, 28, 200)
by n1; its first strength is 0. Nothing in 1.15.40.0 makes walls dirty by itself (the
functions for it have no caller), so cells change only by the sprayer and by loading.

### 12.2 Painting and cleaning a cell

- **Paint** with colour K and amount a: when the cell's colour differs from K, it moves
  toward K by the fraction `0.1 × a / max(strength², 0.001)` (kept unclamped as four
  numbers 0 … 1; the byte colour is cut to its range), so a clean wall takes the colour at
  once and a painted one slowly. Then strength := clamp(strength + a, 0, 0.7).
- **Clean** by v < 0: strength := clamp(strength + v, 0, 0.7); the colour stays.

### 12.3 Drawing **[draw]**

Every cell with strength ≥ 0.01 and a colour that is not fully transparent draws the grime
sprite `i mod G` (§3.4) at scale 1.25, its origin at the cell's centre + (15 (n1 − 0.5),
15 (n2 − 0.5)) (y down), colour × strength on all four channels, at depth 0.8 (over the
decals). Without a grime sprite: a filled rectangle.

### 12.4 Saving

Attribute `backgroundsections` of the hull (`submarine-format.md` §3.4 item 6): cells with
strength > 0.01 as `index:r,g,b,a:strength`, joined by `;`; empty without any. The network
messages (sectors of 16 cells) are not specified here.

## 13. Tick stages (Abyssal)

| Work | Stage |
|---|---|
| Timer advance and authority removal | `TickSet::Hulls`, inside each hull's update after its fires (`game-loop.md` §3.1 step 5) |
| Creation | in the caller's stage (damage, explosions: status effects / attacks; fire: `TickSet::Hulls`; sever: character stage) — creation needs only the target hull, so it is a hull-local push of a command if the caller runs in parallel; apply in a deterministic order (caller order) |
| Cleaning | sprayer use (item stage) |
| Drawing | renderer, from a `RenderSnapshot` per hull: for each decal its texture, clipped source rect, visible top-left (hull-relative), scale, colour with alpha applied, depth order |

Decals never influence the simulation except through: the 10-per-hull limit, the burn
spacing of fires (§5.2) and the network events. Abyssal may keep them in a hull component
(`Vec` of at most 10).

## 14. Edge cases

| Case | Behaviour |
|---|---|
| Hull full | creation returns "no decal" (no eviction); fire keeps trying each update |
| Prefab id unknown | console error, no decal; saves and network as in §10.2, §11.2 |
| Prefab without sprites | original throws; Abyssal: warning at load, "no decal" (§3.3) |
| Decal entirely outside its hull | clipped width or height ≤ 0. The original hands a negative-size source rect to the sprite batch (see §15 item 4); Abyssal draws nothing. Placement, sections and saving still happen |
| Hull smaller than 16 px in either direction | no sections: such decals can never be cleaned |
| Scale 0 (e.g. `decalsize` 0 is refused by the explosion; 0 from other callers) | `trunc(o / 0)` in clipping: division by zero in float gives ±∞/NaN; converting those to int is undefined in C# (x64: `int.MinValue`). Abyssal: a decal with scale ≤ 0 draws nothing and has no affected sections. Not reachable with vanilla data |
| Network rebuild while a client's splatter decal exists | it is cleared with the rest (§7.4) |
| Fire merged | absorbed burn decals get "stop fade-in" (§7.3) |
| Burn decal cleaned away under a living fire | fire keeps the removed reference (§5.2) |
| Save from a client mid-fade | timer may be > lifetime; loading clamps it to the lifetime and the authority removes it at once |
| Hull moved or resized in the editor | positions are hull-relative, so decals follow the hull; clipping is not recomputed (editor only, decals not drawn there) |

## 15. UNVERIFIED (running-game checks)

1. **Overlay order**: in a lit room, a blood decal is drawn behind items and under a
   painted/dirty wall area (paint over decal). Check: spray paint over a blood splatter in
   single player and screenshot.
2. **Sprite reroll on load**: save a round with a large blood decal, reload, compare the
   splatter shape (expected: may change).
3. **Burn decal fade-in**: start a fire wider than 256 px (`fire` console command) and
   time the `burnt` decal reaching full opacity (expected 30 s); extinguish after 10 s
   and check the decal stays at about one third opacity for good.
4. **Fully outside decal**: hit a character standing in a doorway between two hulls so
   that its current hull differs from the limb's position; check whether a mirrored or
   no decal appears (negative source-rect behaviour of the MonoGame fork's sprite batch).
5. **Scale wrap on clients**: host a server, set off an explosion with `decalsize="3.0"`
   (the one vanilla user is a scripted event) and compare the decal size on host and
   client (expected: client smaller, §10.2).
6. **Cleaning rate**: with the vanilla sprayer and ethanol, time how long a `blood` decal
   takes to vanish at a fixed aim (expected: well under a second for small decals; larger
   decals with `m > 1` take longer).

## 16. Worked examples

### 16.1 Blood from a revolver hit

A human (`BloodDecal="blood"`) standing in hull H (rect L = 0, T = 0, W = 400, Hh = 200,
submarine at the origin) is hit in the torso by a revolver round: attack afflictions
`gunshotwound` 24, `bleeding` 16, `stun` 0.3 (`weapons.xml`). Assume no armour and no
damage modifiers.

1. Bleeding 16 is in the effect band 0–20 with vitality decrease 0 → 2:
   `B = lerp(0, 2, 16 / 20) = 1.6` (`afflictions.md` §3.4).
2. `a = clamp(1.6 / 5, 0.5, 1) = clamp(0.32, 0.5, 1) = 0.5`.
3. Authority creates `blood` at the torso's world position, say P = (100, −150).
   Unsynced draws: factor `Range(1.0, 1.5)`, say 1.2 → `s = 0.6`; sprite index
   `Range(0, 3)`, say 1 → source 256,254,128,128, `sw = sh = 128`.
4. `c = (100, −150)`, `q = (100, −150)`.
   `x0 = trunc(100 − 64 × 0.6) = trunc(61.6) = 61`, `y0 = trunc(−150 + 38.4) =
   trunc(−111.6) = −111`, `w0 = h0 = trunc(76.8) = 76`.
5. Overflow: `oL = max(0 − 61, 0) = 0`, `oT = max(−111 − 0, 0) = 0`,
   `oR = max(137 − 400, 0) = 0`, `oB = max(−200 − (−187), 0) = 0`. Not clipped:
   source stays 256,254,128,128.
6. `p = (100 − 38.4, −150 + 38.4) = (61.6, −111.6)`.
7. Sections (cols 25, rows 12): `X = 61`, `B = −111`: xMin = 3, xMax = (61 + 76) div 16
   = 8; yMin = 111 div 16 = 6, yMax = (76 + 111) div 16 = 11 → columns 3–8, rows 6–11
   (36 sections).
8. Drawn: 76.8 px square at world top-left (61.6, −111.6), colour (102, 0, 0, 255),
   alpha 1 for 5980 s, then fading to 0 at 6000 s (fade-out 20 s), then removed.
9. Saved as `<decal id="blood" pos="100,-150" scale="0.6" timer="…" alpha="1" />`
   (`0.6` if the float product prints so; the exact digits are the f32 product of 0.5 and
   the drawn factor).
10. Cleaning with the vanilla sprayer aimed so that 4 of these sections are targeted:
    `m = clamp(128 × 128 × 0.6 / 10000, 1, 25) = clamp(0.983, 1, 25) = 1`; per tick
    (dt = 1/60) each section gives `v = −50 / 4 / 60 = −0.2083`; 4 affected sections
    → base alpha −0.833 per tick: gone (≤ 0.001) after 2 ticks, removed by the next
    authority update.

### 16.2 A fire's burn decal

Fire in hull H2 (L = 0, T = 0, W = 1000, Hh = 300, submarine at the origin): its width
grows past 256 px; at that tick its position is (100, −250) and its size (260, 60)
(`fire.md` §2, §10).

1. No burn decals yet → `AddDecal(burnt, (100 + 130, −250 + 30) = (230, −220), 1)`
   (above the fire's top, as `fire.md` §10 says). Factor `Range(0.9, 1.1)`, say 1.0 →
   `s = 1`; one sprite 512 × 512.
2. `x0 = trunc(230 − 256) = −26`, `y0 = trunc(−220 + 256) = 36`, `w0 = h0 = 512`.
   Overflow: `oL = 26`, `oT = 36`, `oR = max(486 − 1000, 0) = 0`,
   `oB = max(−300 − (36 − 512), 0) = 176`.
   Clipped source: (0 + 26, 0 + 36, 512 − 26, 512 − 212) = (26, 36, 486, 300).
   `p = (230 − 256 + 26, −220 + 256 − 36) = (0, 0)`: the visible part fills the hull's
   top-left 486 × 300 px.
3. World X for spacing = 0 + 486 / 2 = 243.
4. Timer 0, fade-in 30 s: alpha rises linearly; the fire refreshes the timer to
   ≤ 30 every update, so after 30 s it is opaque (colour 255,255,255,255) and stays so
   while the fire lives.
5. The fire spreads right until its right edge exceeds 243 + 256 = 499 → second burn
   decal at the fire's top-right corner, and so on (one per tick at most), up to the
   hull's 10 decals.
6. Fire extinguished at t = 12 s: "stop fade-in" bakes alpha `trunc(255 × 12 / 30) = 102`
   into the colour; the timer becomes 30; the decal shows at 40 % opacity from then on
   and is saved with `timer="30"`; after a reload it shows at full opacity again (§11.2).

### 16.3 Explosion decal

An `<Explosion decal="explosion" decalsize="0.5">` at a point P inside a hull:
`s = 0.5 × Range(0.9, 1.1)` → 0.45–0.55, i.e. a 230–282 px dark mark, lifetime
1 000 000 s, fade-out 20 s (never reached), no fade-in: appears at full opacity at once.
Cleaning it: `m = clamp(512 × 512 × 0.5 / 10000, 1, 25) = 13.1`, so it needs about 13
times as much spraying as the blood decal of §16.1.

## 17. Test plan

Hand-written fixtures only (no install data in the repo):

1. **Prefab parsing**: a decal file with defaults, `scale` without min/max, min/max,
   fade-in larger than lifetime − fade-out (clamped), fade-out larger than lifetime,
   several sprites, a non-sprite child (ignored), `<grime>` entries (indices 0…n), a
   root `<Override>` and a per-entry `<Override>` (only the first child), duplicate
   non-override identifiers across two packages (package error).
2. **Placement and clipping**: table tests of §4.4 for an unclipped decal, clipping on
   each edge, all four edges, a decal fully outside, negative coordinates (trunc vs floor),
   fractional scale truncations; check `p`, clipped source, world X (fire spacing).
3. **Sections**: §4.6 on hulls with 0, 1 and many columns/rows, decals at the hull's
   corners, beyond each edge.
4. **Alpha**: fade-in, steady, fade-out, cleaned during fade-in, refresh, stop fade-in
   baking (alpha-only colour scaling, truncation), lifetime 0.
5. **Limit**: 10 decals admitted, the 11th refused (from each caller kind).
6. **Removal**: authority removes at `timer ≥ lifetime` and at base alpha ≤ 0.001;
   client never removes.
7. **Callers**: the blood size formula for B = 0.5, 1.6, 2.5, 10 (expect 0.5, 0.5, 0.5, 1);
   sever scale clamp; explosion with `decalsize` 0 and empty `decal`; client gate.
8. **Save round trip**: hull with decals → save → load: same id, pos, scale, timer
   (clamped), alpha; unknown id kept verbatim (Abyssal policy, §11.3); 12 decals → 10
   loaded; float text formatting.
9. **Network fields** (once the hull serializer exists): byte-parity of the decal event
   against captured original messages, including a scale above 2 (wrap) and normalised
   positions at 0 and 1.
10. **Cleaning**: §16.1 step 10 numbers; size modifier clamp at 1 and 25; skipping of
    decals already at the threshold.
11. **Parity (`#[ignore]`, install)**: load `DecalPrefabs.xml` and compare the parsed
    table with §3.5; render a resting test sub with hand-placed decals (blood, burnt,
    explosion, clipped at a wall) and compare with an original screenshot (§15 item 1).

## 18. What Abyssal must reproduce exactly vs. may change

- Exactly: prefab parsing and defaults, the limit and admission order, placement and
  clipping integer math, sections, timers and alpha, the callers' scale formulas and
  network flags, save format, network fields and timing (byte parity), draw depth order.
- May change: the random draws are unsynced (any generator is fine, but keep the draw
  order per decal); positions measured with the simulated instead of the draw submarine
  position (§4.5); behaviour where the original throws (§3.3, §10.2, §14).

## 19. Decisions for the user

None. (The save policy of §11.3 follows `AGENTS.md` §5.1.)

## 20. Ledger notes (to apply)

`ledger/decals.toml`:

- `Barotrauma/BarotraumaShared/SharedSource/Decals/DecalPrefab.cs` → `studying`;
  note "spec: docs/specs/decals.md §3".
- `Barotrauma/BarotraumaShared/SharedSource/Decals/DecalManager.cs` → `studying`;
  note "spec: decals.md §3.1, §3.4 (file loading, grime sprites)".
- `Barotrauma/BarotraumaShared/SharedSource/Decals/Decal.cs` → `studying`;
  note "spec: decals.md §4, §6, §8 (placement, clipping, sections, fade, cleaning)".
- `Barotrauma/BarotraumaClient/ClientSource/Decals/Decal.cs` → `studying`;
  note "spec: decals.md §9 (draw)".

Also referenced (ledger entries owned by their subsystems; add a note
"decals: docs/specs/decals.md §…" where the entry exists): `S/Map/Hull.cs` (§4.2, §6.3,
§8, §11), `C/Map/Hull.cs` (§9, §10), `V/Map/Hull.cs` (§10), `S/Map/FireSource.cs`
(§7.3), `S/Map/Explosion.cs` (§7), `S/Characters/Limb.cs` and
`S/Characters/Animation/Ragdoll.cs` (§7), `C/Characters/Health/CharacterHealth.cs`
(§7.4), `C/Items/Components/Holdable/Sprayer.cs` (§8.2).

Follow-ups for other specs (not edited here):

- `character-health.md` §5.5 step 4 lists the hit blood decal under **[client]**; it is
  created on the authority (network flag false) and reaches clients through §10.2.
- The network events of painted sections (§12.4).

## 21. Implementation status (Abyssal)

Implemented from this spec only (no reference source read):

- **Prefabs** (`abyssal-content/src/prefabs/decals.rs`, in `MapPrefabs::decals`): §3.1 file
  layout (root and per-entry `<Override>`, first child only), §3.2 attributes and clamps,
  §3.3 (a prefab without sprites is a warning and makes no decal), §3.4 grime sprites by index
  with `G`, override/duplicate rules, uint identifiers with the collision increment. Texture
  paths get no folder (like particles); whole-texture sprites can be sized with
  `DecalPrefabs::resolve_whole_textures` (vanilla has none). Character `BloodDecal`
  (`CharacterParams::blood_decal`, default `blood`).
- **Simulation** (`abyssal-sim/src/sim/decals.rs`, component `HullDecals` per hull,
  resource `DecalRegistry`): §4 placement, integer clipping, sections; §5 limit (no
  eviction); §6 timers, alpha, refresh, stop fade-in (alpha baked), authority removal (the
  client gate and client mode exist as `DecalRegistry::authority`); §8.1 cleaning
  (`decals::clean_section`), §8.2 `cleanhulls` (`Simulation::clean_all_hulls`, console
  command), §8.3 the sprayer (`sim/sprayer.rs`), §12 paint (`sim/hull_paint.rs`); §11 load/save
  (`Simulation::save_hull_decals`, unknown ids and unknown attributes kept, §11.3).
- **Callers** (§7): limb hits and cosmetic (eating) hits note their bleeding damage in the
  health container (`CharacterHealth::note_blood`), the character pass turns them into
  `BloodSplat` requests created at the next flush (in `TickSet::Structures`, right after the
  hull stage, and in `TickSet::Deferred`); severing reads `CharacterEvent::Severed` (scale
  from the two limbs' masses) and skips events with `disable_effects` (restored state:
  loading `severedjoints`, prosthesis removal; husk conversion when it exists); explosions call `decals::explosion_decal` at step 1 of
  `attacks-and-explosions.md` §9.1; fires go through `decals::BurnSink` (creation, refresh
  every update, stop fade-in on removal, extinguishing and merging; a fire keeps
  `FireDecal { id, x }` references, §5.2).
- **Drawing** (`abyssal/src/view/decals.rs`, `ParticleLists::hull_decals`, renderer step 6):
  one alpha-blended GPU sprite list drawn right after the background copy, before the back
  batch (equivalent to depth 1.0 − 10⁻⁶ k behind every other sprite), hull by hull, older
  first.
- Tests: `sim/decals/tests.rs` (§16.1, §16.2, clipping, sections, alpha, limit, removal,
  cleaning, save round trip, caller scales), `characters/health/tests.rs`
  (`bleeding_hits_note_blood_decals`), `tests/decals.rs` (load, fade, explosions, limit,
  `cleanhulls`, burn decals of a fire), install tests
  `abyssal-content/tests/decals_upgrades_install.rs` (§3.5 table, every `BloodDecal`
  exists) and `abyssal-sim/tests/decals_upgrades_install.rs` (blood from a revolver-like hit
  on Humpback, explosion decal).

Deviations and gaps:

- Timers advance and removal runs in one pass over all hulls after the hull stage instead
  of inside each hull's update (§13); nothing between them reads decals, so the result is
  the same.
- Blood requests are created when the requests are flushed (same tick, after the
  character stage) rather than inside the damage call; the unsynced draws happen then.
- The bleeding-particle splatter (§7.4) is left out on purpose: it cannot be seen in the original.
- Network events (§10) and the sprayer (§8.2) are hooks only (no networking, no sprayer
  component). Paint (§12.3) is drawn right after the decals, so it is
  under a sprite of depth 0.8 to 1 that the original draws below it; without a grime sprite
  nothing is drawn.
- Runtime hulls (docking) get a `HullDecals` on their first decal; fires in such hulls
  make no burn decals until then.

Spec answers to the implementer's questions (2026-12-21), with the code changes they need:

- §3.2 texture paths: confirmed, no folder is prepended. The current code is right.
- §7.5 "disable sever effects": **code change**. `CharacterEvent::Severed` (or the break
  itself) needs the flag. Set it true on the three restore routes: health loaded from a
  save, husk transformation, prosthesis removal. A client sets it from the status message.
  Skip the blood decal when it is true. All play routes (attempt, eating, sub-body crush,
  console) keep false. Until the change, restore routes wrongly add blood once any of them
  exists.
- §7 limb-hit blood: `character-health.md` §5.5 step 4 now marks it **[authority]**, which
  matches the current code. No change.
