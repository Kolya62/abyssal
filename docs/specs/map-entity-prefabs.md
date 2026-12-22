# Map entity prefabs: structures and items (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes how the original
loads `Structure` and `Item` prefabs and how it draws structure and item instances of a
submarine in their resting state (sub editor look, nothing simulated). Written in our own
words; no code copied. Simulation-side prefab data is only listed (§6).

Path abbreviations: `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`S/` = `Barotrauma/BarotraumaShared/SharedSource/`, `L/` = `Libraries/`.

## Sources

- `S/ContentManagement/ContentFile/StructureFile.cs`, `S/ContentManagement/ContentFile/ItemFile.cs`,
  `S/ContentManagement/ContentFile/GenericPrefabFile.cs` (element dispatch)
- `S/Prefabs/Prefab.cs` (identifier rule), `S/Prefabs/IImplementsVariants.cs` (variant XML merge)
- `S/Map/MapEntityPrefab.cs` (shared prefab attributes, categories, name/alias lookups)
- `S/Map/StructurePrefab.cs`, `C/Map/StructurePrefab.cs`
- `S/Items/ItemPrefab.cs`, `C/Items/ItemPrefab.cs` (incl. broken, contained, decorative sprites)
- `S/Sprite/Sprite.cs`, `C/Sprite/Sprite.cs` (sprite element, texture cache, simple and tiled drawing)
- `S/Sprite/SpriteSheet.cs`, `C/Sprite/SpriteSheet.cs`, `C/Sprite/DecorativeSprite.cs`
- `C/Utils/TextureLoader.cs` (texture upload, compression), `S/Utils/ToolBox.cs`
  (`CleanUpPathCrossPlatform`, `CorrectFilenameCase`), `S/ContentManagement/ContentPath.cs`,
  `S/Serialization/XMLExtensions.cs` (`DoesAttributeReferenceFileNameAlone`)
- `S/Serialization/SerializableProperty/SerializableProperty.cs` (property defaults and saving)
- `S/Map/MapEntity.cs`, `C/Map/MapEntity.cs` (sprite depth, flips, back/front classification,
  draw depth tie-breaker, list order)
- `S/Map/Structure.cs`, `C/Map/Structure.cs` (orientation, sections, texture offset, drawing)
- `S/Items/Item.cs`, `C/Items/Item.cs` (instance properties, active sprite, drawing)
- `S/Items/Components/Signal/LightComponent.cs`, `C/Items/Components/LightComponent.cs`,
  `C/Map/Lights/LightSource.cs` (light parameters, light sprite)
- `S/Items/Components/Signal/Wire.cs`, `C/Items/Components/Signal/Wire.cs`
- `S/Items/Components/Door.cs`, `C/Items/Components/Door.cs`
- `S/Items/Components/ItemContainer.cs`, `C/Items/Components/ItemContainer.cs`, `S/Items/RelatedItem.cs`
- `S/Items/Components/Ladder.cs`, `C/Items/Components/Ladder.cs`
- `S/Items/Components/Turret.cs`, `C/Items/Components/Turret.cs`
- `S/Items/Components/Holdable/Holdable.cs` (attached items, depth when dropped)
- `S/Items/Components/ItemComponent.cs` (drawable component interface, texture folder)
- `C/Items/Components/Machines/Engine.cs`, `C/Items/Components/Power/PowerContainer.cs`,
  `C/Items/Components/Signal/MotionSensor.cs`, `C/Items/Components/Signal/WifiComponent.cs`,
  `C/Items/Components/TriggerComponent.cs`, `C/Physics/PhysicsBody.cs` (other drawables, only listed)
- `C/Map/Submarine.cs` (`DrawBack`, `DrawFront`, `DrawDamageable`, culling)
- `C/Screens/SubEditorScreen.cs` (`Draw`, editor light handling), `C/Screens/EditorScreen.cs`,
  `S/Settings/GameSettings.cs` (editor background colour)
- `C/Screens/GameScreen.cs` (`DrawMap`: passes and render targets)
- `L/MonoGame.Framework/Src/MonoGame.Framework/Graphics/SpriteBatch.cs`, `SpriteBatcher.cs`,
  `SpriteBatchItem.cs`, `Texture.cs` (sort keys, texture sorting key) — Ms-PL: reference only
- `S/ProcGen/PerlinNoise.cs` (noise used by decorative sprite animation)
- `S/Utils/IdRemap.cs` (runtime entity ids; only referenced)
- Install: `Content/ContentPackages/Vanilla.xml`, `DLC/Home & Harbor/filelist.xml`, every
  `Item` and `Structure` file they list (`Content/Items/**`, `Content/Map/StructurePrefabs.xml`,
  `Content/Map/Outposts/OutpostStructurePrefabs.xml`, …), `Content/Submarines/Humpback.sub`
  (instance attributes as saved by the original)

Related specs: `content-packages.md` §2 (content types), §4 (paths), §5.2 (overrides,
`<Clear>`), §5.3 (variant merge), §6 (errors); `xml-reading.md` (attribute parsing);
`submarine-format.md` (the `.sub` file: instance attributes, prefab lookup, entity ids);
`world-rendering.md` (frame composition, camera, lighting, LOS, water, damage shader);
`ui-style.md` §2.5 and `gui-layout.md` §1 (non-premultiplied blending). This spec owns
the prefab side and the per-entity drawing rules; the other two own the file and the
frame.

Abyssal state when this spec was written: no prefab loader and no variant merge exist
yet (`abyssal-xml` has the element tree and value parsers, `abyssal-content` has
packages and sounds, `abyssal-platform` has the case-insensitive resolver).

## 0. Terms and coordinates

- **World coordinates**: pixels, **Y up**. An entity's `rect` is `x, y, w, h` where
  `(x, y)` is the **top-left** corner, so the rect covers `x … x+w` and `y−h … y`. The
  entity position is the rect centre `(x + w/2, y − h/2)` (floats).
- **Screen / sprite-batch coordinates**: Y down. Every draw call negates world Y.
- A rotation passed to a sprite draw is in radians, **positive = clockwise on screen**.
- **Depth** (layer depth): 0 = front, 1 = back. Sorting is described in §5.
- `.sub` rects are relative to the submarine origin; the original adds the sub's hidden
  position and draw position (`submarine-format.md` §2.1, §7). For a static picture,
  `.sub` coordinates can be drawn directly (plus a constant offset).
- "Resting state" = what the sub editor shows right after loading: nothing updated, all
  animation timers at 0, conditions and component states as saved in the `.sub`.

## 1. Content files and prefab elements

### 1.1 Content types

- `<Structure file="…"/>` in a package file → structure prefab file; `<Item file="…"/>` →
  item prefab file. Both are required in a core package (`content-packages.md` §2.1).
- Vanilla lists 5 `Structure` files and 79 `Item` files; Home & Harbor 1 and 37 (§7).

### 1.2 Element dispatch inside a file

The root and every container element are classified by element name, case-insensitively,
in this order:

1. `Override` → every child is processed as an override (the flag sticks at any depth).
2. `Clear` → marks the file as a clearing file for this prefab type (`content-packages.md` §5.2).
3. A prefab element (see below) → one prefab.
4. A plural container → its children are processed with the same override flag.

Plural names: item files `Items`; structure files `Prefabs` and `Structures`. **Every
other element name is a prefab element** (the singular test is "not plural"). So vanilla
structure files use arbitrary prefab element names (`label`, `fin`, `sshellA`, `OpDeco`, …,
only some are `Structure`), and item files contain `<Item>` as well as names like
`banditprops` or `Bandage`. Consequences:

- The element name of a prefab carries no meaning (except as a structure's last-resort
  name, §1.6).
- In an item file, a nested `<Structures>` element would be read as an item, not a
  container. Comments are not elements and are skipped.
- Step 4's "else invalid element" branch can therefore never be reached for these two
  file types.
- Child order: debug builds shuffle children on purpose; release keeps document order.
  Nothing for drawing depends on it except list order ties (§5.2).

### 1.3 Identifiers

- `identifier` attribute (identifier rules: `xml-reading.md` §4.8).
- If it is empty and the prefab has a non-empty `name` and its `category` parses to a
  value containing the `Legacy` flag, an identifier is generated:
  `legacystructure_<name without spaces>` or `legacyitem_<name without spaces>`.
- Still empty → the prefab constructor **throws**. The exception aborts loading the file,
  which fails the whole package (`content-packages.md` §6.3). The later "has no
  identifier" console error in both prefab types is unreachable.
- Vanilla: 22 legacy items have no identifier (generated); all structures have one.

### 1.4 Overrides and duplicates

Exactly the rules of `content-packages.md` §5.2: a second base definition of an id is an
error that fails that package; overrides are resolved by package index; `<Clear>` hides
lower-priority prefabs. Structures and items are separate collections: the same id may
exist once as a structure and once as an item. Vanilla has 23 item overrides (all in
Home & Harbor, e.g. `farmerworkstation`, `mudraptorexhausttubes`) and no structure
overrides.

### 1.5 Variants (`variantof` / `inherit`)

- **Items only.** Structure prefabs do not support variants: a `variantof` attribute on a
  structure is ignored and the element is loaded as a normal prefab (it then needs its
  own `<Sprite>`). Vanilla: 266 item variants, 0 structure variants.
- An item with a parent defers all parsing until the collection resolves the parent; then
  the variant's XML is merged onto the parent's XML (`content-packages.md` §5.3) and the
  merged element is parsed as if it were a normal item.
- Texture paths in variants (in addition to §5.3's `%ModDir%` rewrite):
  1. Before merging, every element of the **variant's own** XML whose `texture` is a bare
     file name (§2.5) is rewritten to `<folder of the variant's file>/<name>` — but only if
     that file exists; otherwise the bare name is kept.
  2. When the merged element is parsed, bare file names left over are resolved against
     the **parent's** file folder (so inherited sprites keep working).
- The variant uses the parent's prefab for later folder lookups of item components too
  (§2.5).
- Abyssal: the merge is not implemented yet; implement it once in `abyssal-xml` or
  `abyssal-content` for items (characters and missions use it later).

### 1.6 Prefab attributes shared by structures and items

| Attribute | Type / default | Meaning for drawing and lookup |
|---|---|---|
| `identifier` | identifier | §1.3 |
| `name` | string, "" | "original name": legacy identifier, last-resort display name, alias for items |
| `nameidentifier` | identifier | text key `EntityName.<x>` instead of `EntityName.<identifier>` |
| `fallbacknameidentifier` | identifier | fallback text key `EntityName.<x>` |
| `description`, `descriptionidentifier` | string / identifier | tooltip only |
| `category` | `MapEntityCategory` flags | structures default `Structure`, items `Misc`; the list is parsed as a whole: one unknown name (vanilla: "Weapons,Machine") → default, silently; `Thalamus` → `Wrecked` with subcategory `Thalamus` |
| `subcategory` | string, "" | editor grouping only |
| `tags` | list | see below |
| `allowedlinks` | identifier list | editor linking only |
| `aliases` | string list, lowercased | alternative names for `.sub` lookups (§1.7) |
| `hideinmenus`, `hideineditors` | bool, false | editor/menu lists only; never affect drawing |
| `linkable` | bool, false | editor only |
| `resizehorizontal`, `resizevertical` | bool, false | instance rect may be stretched; items: switches to tiled drawing (§4.6) |
| `spritecolor` | colour, white | default sprite colour of new instances (§3.4, §4.4) |
| `scale` | float, 1 | default instance scale |
| `allowedupgrades` | string | not drawing |
| child `<HideLinkedEntity tag="…"/>` / `tags="…"` | | in game, linked entities with these tags are hidden; the editor shows them |

Categories (flag values): None 0, Structure 1, Decorative 2, Machine 4, Medical 8,
Weapon 16, Diving 32, Equipment 64, Fuel 128, Electrical 256, Material 1024, Alien 2048,
Wrecked 4096, ItemAssembly 8192, Legacy 16384, Misc 32768 (comma lists allowed).

Name resolution (only needed for tooltips and legacy lookups): text `EntityName.<nameidentifier
or identifier>`, falling back to `EntityName.<fallbacknameidentifier>`, then to the
`name` attribute. Structures whose parent element has `prefabtype="wrecked"` and items in
category `Wrecked` use the `wreckeditemformat` text with `[name]`.

Tags:
- Structures: the `tags` attribute split on `,`, each part trimmed; an empty attribute
  yields one **empty** tag (quirk, harmless). A structure with `body="true"` also gets `wall`.
- Items: identifier list (empty parts dropped); if any descendant element is named
  `LightComponent`, the tag `light` is added.

Aliases:
- Items: the `aliases` list (lowercased) **plus** the lowercased `name` attribute (which
  may be the empty string).
- Structures: only the `aliases` list. The original intends to add the name too, but the
  result is discarded (immutable set), so it does not happen.

### 1.7 How a `.sub` refers to prefabs

Authoritative description: `submarine-format.md` §8.1 (which also covers the
structure-to-item conversion when a structure identifier only matches an item). Summary
of the prefab-side rules:

- **Item** element (`name`, `identifier`):
  1. Both empty → console error, item skipped.
  2. Empty identifier → use `legacyitem_<name without spaces>`.
  3. Exact identifier lookup (case-insensitive).
  4. Not found and `name` non-empty → first item whose aliases contain the lowercased name.
  5. Still not found → first item whose aliases contain the identifier string **as
     written** (aliases are lowercase, so an identifier with capitals never matches here).
  6. Still not found → console error, item skipped. "First" means collection enumeration
     order (UNVERIFIED which order; vanilla has no conflicting aliases).
- **Structure** element:
  - Non-empty identifier → exact identifier lookup only. **Aliases are not consulted.**
    Not found → console error, structure skipped.
  - Empty identifier (legacy) → search all map entity prefabs (core entities, structures,
    items, item assemblies, in that order) for a prefab whose localized name, `name`
    attribute or any alias equals the `.sub` `name` ignoring case; with several matches
    prefer one that is not `hideinmenus`, then a non-variant item; the result is used only
    if it is a structure. The original's third fallback (identifier lookup) uses the empty
    identifier and never finds anything. Because the localized name takes part, the result
    can depend on the language (UNVERIFIED in practice; old subs only).

## 2. The sprite element

### 2.1 Element names

Elements parsed with the common sprite rules include `Sprite`, `BackgroundSprite`,
`BrokenSprite`, `ContainedSprite`, `InventoryIcon`, `DecorativeSprite`, `BarrelSprite`,
`RailSprite`, `ChargeSprite`, `SpinningBarrelSprite`, `SchematicSprite`, `WeldedSprite`,
`UpgradePreviewSprite`, `MinimapIcon`, `InfectedSprite`, `DamagedInfectedSprite`,
`LightTexture`, `LightSprite`, `WireSprite` (the original's name list for reloading is not
complete; any element a prefab or component chooses to read as a sprite uses these rules).

### 2.2 Attributes

| Attribute | Default | Rule |
|---|---|---|
| `texture` | — | required (§2.5). Missing/empty → console **error** ("doesn't have a texture") and the sprite is unusable |
| `sourcerect` | absent | `x,y,w,h` in texels, parsed as a 4-vector (≥3 components, missing W = 0) |
| `sheetindex` | absent | `col,row` point; if the attribute is present it **replaces** `sourcerect` (§2.3) |
| `sheetelementsize` | 0,0 | `w,h` point, cell size for `sheetindex` |
| `origin` | 0.5,0.5 | relative to the source rect (0..1); pixel origin = origin × source size |
| `size` | 1,1 | relative to the source rect; `size` in pixels = size × source size. Not used by plain drawing; prefabs use it as the default entity size (§3.3, §4.3) |
| `depth` | 0.001 | clamped to **[0.001, 0.999]** |
| `name` | absent | sprite name for hot reload only; if absent, prefabs set it to the prefab's display name |
| `compress` | true | allow DXT5 compression (§2.6) |
| `canflipx`, `canflipy` | true | read from a prefab's main `<Sprite>` only: may the **sprite** mirror when the instance is flipped (§3.6, §4.6) |
| `fliphorizontal`, `flipvertical` | false | structures' `<Sprite>` and `<BackgroundSprite>` only: initial sprite flip. `flipvertical` **replaces** a horizontal flip (assignment, not OR) |
| `color` | white | `<BackgroundSprite>` of structures only (§3.6) |

Ignored by the sprite itself (present in vanilla data, no effect on prefab sprites):
`premultiplyalpha` (no code reads it in 1.15.40.0), `offset`, `scale`, `rotation`,
`alpha`, `spritecolor`, `horizontal`, `limb`. Decorative, contained, broken, light and
wearable sprites read extra attributes of their own (sections below; wearables are out of
scope).

Values are parsed as in `xml-reading.md` (§4.4: a vector with the wrong component count
is an error and becomes zero).

### 2.3 Source rectangle

1. Start from `sourcerect` (absent → `0,0,0,0`).
2. If a `sheetindex` attribute exists: source = (`col × cellW`, `row × cellH`, `cellW`,
   `cellH`) from `sheetelementsize`. Absent `sheetelementsize` gives a zero rect.
3. Prefab sprites are **lazily loaded** (texture read when the first instance appears).
   For a lazy sprite, a zero source size is fixed when the texture loads: if **both** width
   and height are 0, the rect becomes the whole texture (position kept from step 1/2),
   and `size` and `origin` are recomputed from it. A rect with only one zero component
   stays as is for lazy sprites (non-lazy sprites replace each zero component separately).
   UNVERIFIED in practice (vanilla always gives full rects).
4. Prefab `<Sprite>` without both `sourcerect` and `sheetindex` → console **error**
   ("sprite sourcerect not configured"), which fails a mod package (`content-packages.md`
   §6.3). The check looks at the merged XML for variants.
5. A `<Sprite>` may contain `<override language="…">` children; for the current game
   language, its `texture`, `sourcerect` and `sheetindex`/`sheetelementsize` replace the
   sprite's own. Vanilla items and structures do not use this.

### 2.4 Origin and flips

- The pixel origin is the pivot for position, rotation and scale (standard sprite batch
  semantics: the origin point of the source rect lands on the draw position).
- A flip effect mirrors the texture **inside the same quad**; the quad is not moved. To
  keep the pivot on the mirrored point, callers mirror the origin themselves where noted
  (items do, §4.6; structures use their own tiling, §2.8).

### 2.5 Texture path resolution

The `texture` value goes through the content path rules of `content-packages.md` §4
(`%ModDir%`, `%ModDir:<x>%`, working-directory relative paths, separators, Linux case
correction that also trims trailing whitespace of each path segment), with one addition:
**a folder may be prepended**.

- "Bare file name" = non-empty, contains no `/` and no `%ModDir` (case-insensitive).
  Backslashes are **not** checked, so `Content\Items\x.png` counts as bare (and then gets a
  folder prepended); vanilla does not do this.
- For a bare file name, these elements prepend the folder of the prefab's XML file (for a
  variant: the parent's file, §1.5):
  - items: `<Sprite>`, `<BrokenSprite>`, `<DecorativeSprite>`, `<ContainedSprite>`,
    `<InventoryIcon>`, `<MinimapIcon>`, `<UpgradePreviewSprite>`, `<InfectedSprite>`,
    `<DamagedInfectedSprite>`; inside components, the `Door` sprites and some HUD sprites
    of `Turret`/`RangedWeapon`;
  - structures: only `<DecorativeSprite>`.
- Everything else gets **no** folder: structure `<Sprite>` and `<BackgroundSprite>`,
  `LightComponent` sprites, `Turret` barrel/rail sprites, `Ladder` background, `Wire`
  sprite, `<UpgradeOverride>` decorative sprites. A bare name there resolves against the
  working directory (the game folder) — usually a missing file. Vanilla always uses full
  `Content/...` or `%ModDir%/...` paths in these places (§7).
- Missing file: lazy prefab sprites report "Sprite … not found" as a console error when
  the first instance is created, not at package load; the sprite draws nothing.
- Trailing whitespace: 11 vanilla outpost structures use
  `texture="Content/Map/Outposts/Art/EngineerColonyModule.png "`. On Linux the case
  correction trims each segment, so it resolves; on Windows the OS ignores trailing
  spaces (UNVERIFIED for .NET on Windows). Abyssal must trim trailing whitespace of each
  segment when resolving.
- 167 vanilla texture references differ in case from the file (e.g.
  `Content/Map/NeonSign_light.png`); resolve case-insensitively (`abyssal-platform`).

### 2.6 Texture loading and blending

- One texture per resolved full path (case-insensitive key), shared by all sprites.
- Decoded to RGBA8, **not premultiplied**; no mipmaps.
- If the player setting "compress textures" is on and `compress` is true and both
  dimensions are multiples of 4, the texture is DXT5-compressed (lossy). Otherwise
  uncompressed; a vanilla texture with other dimensions logs an error when compression is
  on (warning for mods). Abyssal does not need to compress; parity screenshots must allow
  for DXT5 error when the original had compression on.
- All map sprite passes use **non-premultiplied alpha blending** and, unless stated, the
  default linear-clamp sampler.

### 2.7 Simple draw

A simple draw places the source rect with: position, colour (multiplied with texels),
rotation (sprite's own rotation, 0 for XML sprites, plus the caller's), pixel origin,
scale (uniform or per axis), flip effects, depth (caller's or the sprite's `depth`).

### 2.8 Tiled draw

Used for structures, resizable items, ladder backgrounds and decorative sprites of
resizable entities. Inputs: top-left or pivot position `P`, target size `T` (screen
pixels), flip effects, rotation `r`, origin `O` (screen pixels, default 0), colour,
start offset `S` (screen pixels, default 0), texture scale `k` (per axis, default 1),
depth. Source rect size `(sw, sh)`.

1. Final quad rotation `a = r + sprite rotation`, **negated if exactly one of the passed
   flip effects is set**.
2. Unit vectors `ax = (cos a, sin a)` and `ay = (−sin a, cos a)` (screen space).
3. Start offset in texels, wrapped: `ox = (Sx / kx) mod sw`, `oy = (Sy / ky) mod sh`
   (remainder keeps the sign of the operand; callers pass non-negative offsets).
4. Tile counts: `nx = ceil((Tx + ox·kx) / (sw·kx))`, likewise `ny`.
5. Lay tiles column by column, then row by row inside a column, starting at local position
   `(−ox, −oy)`:
   - the first column/row starts inside the texture: its source slice is cut by the
     **whole-texel** part of the offset (truncated), and it is placed at local 0;
   - the last column/row is shortened so it does not pass `T`; the overshoot is converted
     to texels and **truncated**, so the last tile may still pass the edge by less than
     one scaled texel;
   - each slice is drawn at the current local position with scale `k`; the local position
     then advances by the slice size × `k`.
6. Flips mirror the **positions** of slices inside `T` (`x → Tx − x − sliceW·kx`, same for
   Y) and each slice is drawn with the flip effects, so the whole tiled picture is mirrored.
7. Each local position `(x, y)` is mapped to `P − (ax·Ox + ay·Oy) + ax·x + ay·y`: the
   tiling is rotated about the point `P` (where the origin `O` lies).
8. Every slice uses the same depth.

A tiled draw never stretches: the texture repeats with period `sw·kx` × `sh·ky`.

## 3. Structure prefab

### 3.1 Attributes

Drawing-relevant (all `[Serialize]`d on the prefab, case-insensitive names):

| Attribute | Default | Meaning |
|---|---|---|
| `width`, `height` | 0 | legacy default size (§3.3) |
| `size` | 0,0 | default size (§3.3) |
| `texturescale` | 1,1 | default texture scale of new instances, clamped to [0.01, 10] per axis |
| `ishorizontal` | absent | forces the orientation (§3.5) |
| `body` | false | has collision; makes it a wall (`wall` tag, damage pass §5.3) |
| `platform` | false | platform walls are not drawn in the damage pass |
| `bodywidth`, `bodyheight` | 0 | body size; used for orientation (§3.5) |
| `castshadow` | false | default for instances; LOS/light only (not drawn) |
| `stairdirection` | `None` | `None`/`Left`/`Right`; stairs (sim) |
| `spritecolor` | white | default colour of **new** instances only (§3.4) |
| `scale` | 1 | default scale of new instances |
| `resizehorizontal`, `resizevertical` | false | §1.6 |
| `allowrotatingineditor` | true | editor only |
| `noaitarget`, `health`, `minhealth`, `indestructibleinoutposts`, `bodyrotation`, `bodyoffset`, `stairangle`, `damagesound`, `damageparticle`, `allowattachitems` | | simulation (§6) |

Present in vanilla data but not read by structures: `canflipx`/`canflipy` on the
structure element (only the `<Sprite>` attributes count), `noninteractable`.

### 3.2 Child elements

| Child | Rule |
|---|---|
| `<Sprite>` | main sprite, lazy, path without folder (§2.5); reads `canflipx`, `canflipy`, `fliphorizontal`, `flipvertical`. The **last** one wins if repeated |
| `<BackgroundSprite>` | optional, lazy, no folder. If it has no `sourcerect`, it copies the main sprite's source rect (and recomputes its origin from its own `origin`, default 0.5,0.5) — this needs a `<Sprite>` **before** it. Reads `fliphorizontal`, `flipvertical`, `color` (default white) |
| `<DecorativeSprite>` | §4.7 (same rules as items); folder for bare names |
| `<Light>` | a light source (light map only, not drawn in the sprite passes); not in phase 3 |
| `<HideLinkedEntity>` | §1.6 |
| `<Upgrade>` | version upgrade of properties (sim/compat) |

A structure without `<Sprite>` cannot be used: the size fallback (§3.3) dereferences the
missing sprite and the constructor throws when `size`, `width` and `height` are all
absent, failing the package (derived).

### 3.3 Default size

If `size` is absent: if neither `width` nor `height` is present, the size is the main
sprite's source rect size; otherwise `(width, height)` (missing one = 0). Note that a lazy
sprite without a source rect has size 0 at that moment. The editor places new structures
with `size × scale`; `.sub` instances always carry their own rect.

### 3.4 Instance state that affects drawing

Read from the `.sub` `<Structure>` element (`submarine-format.md` §3.2 owns the element;
listed here because drawing depends on them). Every `[Serialize]` property of the instance is first
reset to its **declared default**, then set from the `.sub` attributes. So a `.sub`
structure does **not** inherit the prefab's `spritecolor`, `texturescale` or `scale`; it
uses the `.sub` value or the default. The original always saves editable properties, so
real `.sub` files contain all of them.

| Attribute | Default | Notes |
|---|---|---|
| `rect` | — | instance rect (§0); on non-resizable axes the real size is file size × (`Scale` ÷ prefab scale), truncated (`submarine-format.md` §2.3) |
| `flippedx`, `flippedy` | false | applied after the properties: toggles the instance flip; the sprite flip toggles only if the prefab sprite `canflipx`/`canflipy`. Structures do **not** negate their rotation when flipped |
| `Rotation` | 0 | degrees, wrapped to (−180, 180] |
| `Scale` | 1 | clamped to [0.1, 10] |
| `TextureScale` | 1,1 | clamped to [0.01, 10] per axis |
| `TextureOffset` | 0,0 | stored wrapped: each axis positive-modulo (source size × texture scale × scale) of that axis. Old subs: §3.7 |
| `SpriteColor` | white | colour of the main and decorative sprites |
| `SpriteDepth` | none | override of the sprite depth, clamped to [0.001, 0.999999]; saved for every structure, so in practice always set |
| `UseDropShadow` | if absent: has a body | §3.6 |
| `DropShadowOffset` | 0,0 | §3.6 |
| `HiddenInGame` | false | in the editor drawn with colour × 0.5 (all four channels); in game not drawn |
| `<section i="…" damage="…"/>` | | wall section damage (§3.5) |

### 3.5 Orientation and sections

- Orientation ("horizontal"): `ishorizontal` if given; else horizontal if only
  `resizehorizontal`, vertical if only `resizevertical`; else horizontal iff body width >
  body height, where the body size is `bodywidth × scale` (or the rect width if
  `bodywidth` is 0), likewise for height. `scale` here is the **prefab's** scale: the
  orientation is decided in the constructor, after the base constructor has set the prefab
  scale and before the instance `Scale` attribute is read (`wall-damage.md` §3.1).
- Sections only matter for drawing when a wall is damaged:
  - A structure with `body` is split along its orientation into sections of **96** pixels
    (the last one shorter): horizontal → columns from the rect's left edge, vertical →
    rows from the top edge. When flipped on the split axis, the sections are laid out from
    the opposite edge and indexed in reverse, so section 0 is still at the left/top and the
    shortened section is at the left/top.
  - Non-body structures normally have one section (the whole rect); flipped on their main
    axis they get sprite-sized sections (no drawing effect).
- An undamaged structure is drawn as **one** tiled rect covering all sections (§3.6). A
  damaged one is drawn per section with the texture continuing across sections.

### 3.6 Drawing a structure

Inputs: instance rect `R`, rotation `ρ` (radians), flips, scale `s`, texture scale `t`,
texture offset `o`, colour `c`, depth `d` (§5.2). Let `C = (R.x + R.w div 2, R.y − R.h div 2)`
using **integer** halves (so odd sizes put the picture half a pixel left/up of the float
centre). Sprite effects `E` = prefab sprite flips XOR instance sprite flips.

**Rotation sign** for both sprites: start from `ρ`, negate if the sprite's own effects
have exactly one flip, then the tiled draw negates again if `E` has exactly one flip.
Net effect: the rotation is negated iff the **instance** sprite flip has exactly one axis.

1. **Background sprite** (only in the back pass, §5.3, and never in wiring mode): tiled
   draw at pivot `C` (screen Y negated) with origin = rect size / 2, target = rect size,
   texture scale `t·s`, start offset = positive modulo of `−o` by (background source size
   × `t·s`) per axis, colour = the prefab's background `color` (not the instance colour,
   no highlight), effects = background flips XOR instance flips, depth =
   max(tie-broken background depth, `d` + 0.000001).
2. **Drop shadow** (only with a background sprite and `UseDropShadow`): the background
   sprite again, same parameters, shifted by the shadow offset, colour black × 0.5
   (`0,0,0,127`), depth = (`d` + background `depth`) / 2. Offset: `DropShadowOffset` if
   non-zero; else 10 pixels pointing to the submarine origin across the structure's axis —
   horizontal structures move vertically by sign(−centre Y) × 10, vertical ones
   horizontally by sign(−centre X) × 10, in `.sub` coordinates (sign(0) = 0, no shadow
   shift). Without a submarine: 10 pixels up.
3. **Main sprite**, drawn only in the pass whose "back" flag equals (effective depth >
   0.5) (§5.3): tiled draw of the main sprite at pivot `C` with origin rect size / 2,
   target = section rect, texture scale `t·s`, colour `c`, depth `d`, effects `E`, start
   offset = section's offset from the rect's top-left (0 for the merged undamaged rect) +
   positive modulo of `−o` by (main source size × `t·s`). For a section, the pivot is the
   section's top-left rotated about the rect's top-left (sign handling as above) plus
   half the rect size; flipped-on-axis sections measure their offset from the opposite edge.
   In game, damaged sections use the damage shader with a cutoff from the section damage
   (not in phase 3).
4. **Decorative sprites** (same pass as the main sprite; active ones only, §4.7):
   offset × `s`, mirrored per axis when the instance is flipped on that axis and the
   prefab sprite can flip; rotated by `−ρ` about the entity position; drawn at
   position + offset with the decorative sprite's origin, rotation = decorative rotation
   + `ρ`, scale = decorative scale × `s`, colour `c`, effects = `E` XOR decorative flips,
   depth = min(`d` + (decorative depth − prefab sprite depth), 0.999).

Not in the resting picture: highlight colours, the selection rectangle, wiring-mode
transparency (colour × 0.15), the collapse effect offset.

### 3.7 Texture offset of old subs

For subs saved by game version ≤ **1.2.7.0** the saved `TextureOffset` is converted once
at load, because tiled drawing of flipped/scaled/offset sprites changed after that
version. With saved offset `o`, rect size `T`, main source size `S`, `k = s·t`, flip
signs `f` (−1 on a flipped axis):

1. `o' = o ⊙ f`.
2. Per axis: `q = posmod(trunc(−o'), S)`, then `q = (q / k) mod S`.
3. For a flipped axis: `m = T mod (S·k)`, `g = (S·k − m) / k`, rounded to the nearest
   integer if it is nearly integral; unflipped axes `g = 0`.
4. Per axis, if `q + g > S`: `q = (q + (q + g − S)·(k − 1)) mod S`.
5. Result `−(q ⊙ k ⊙ f)`; then stored wrapped as in §3.4.

## 4. Item prefab visuals

### 4.1 Attributes

| Attribute | Default | Meaning |
|---|---|---|
| `scale` | 1 | default scale (instances clamp to [`minscale`, `maxscale`] = [0.01, 10] by default) |
| `spritecolor` | white | default sprite colour |
| `size` | main sprite `size` | default entity size (§4.3) |
| `canflipx`, `canflipy` (item element) | true; `canflipy` defaults to **false** if the item has a `<Holdable>` child | may the item be flipped at all; if not, the flip flag is cleared |
| `allowrotatingineditor` | true | if false, the `Rotation` property ignores writes (rotation stays 0) |
| `usecontainedspritecolor` | false | the sprite colour becomes the first contained item's `ContainerColor` |
| `resizehorizontal`, `resizevertical` | false | tiled drawing (§4.6) |
| `isshootable`, `texturescale`, `width`, `height` | | not used for drawing (`texturescale`, `width`, `height` on items are ignored entirely) |

### 4.2 Sprite-type children

| Child | Rule |
|---|---|
| `<Sprite>` | main sprite (lazy, folder rule). Reads sprite `canflipx`/`canflipy`. Its `size` becomes the default size. No `<Sprite>` → console error "has no sprite" and a placeholder texture |
| `<BrokenSprite>` | lazy, folder rule; `maxcondition` (0, clamped 0–100, percent), `fadein` (false), `offset` (point, 0,0). A fade-in sprite with `maxcondition` ≤ 0 logs a warning. List order: see below |
| `<DecorativeSprite>` | §4.7 |
| `<ContainedSprite>` | sprite used while contained (§4.5); attributes `usewhenattached` (false), `decorativespritebehavior` (`None`/`HideWhenVisible`/`HideWhenNotVisible`), `allowedcontaineridentifiers`, `allowedcontainertags` |
| `<InventoryIcon>`, `<MinimapIcon>`, `<UpgradePreviewSprite>` (`scale`) | not drawn in the world |
| `<InfectedSprite>`, `<DamagedInfectedSprite>` | ballast flora only (`ballast-flora.md` §9.2); not in phase 3 |
| `<UpgradeOverride identifier="…">` with `<DecorativeSprite>` children | extra decorative sprites drawn when the instance has that upgrade (no texture folder) |

Broken sprite list order (quirk): each new broken sprite is inserted at index *i* where
*i* is the last index whose existing `maxcondition` is lower than the new one's (0 if
none), so the list is **not** simply sorted. Reproduce the insertion as described.

### 4.3 Size and rect

- Default size: the `size` attribute if present, else the main sprite's `size`
  (source size × relative `size`).
- A `.sub` item with a rect of width and height 0 gets `default size × prefab scale`.
- A non-resizable item draws its sprite at source size × instance scale centred on the
  rect centre (minus the origin effect); the rect does **not** stretch the sprite.

### 4.4 Instance state that affects drawing

An item instance first takes all `[Serialize]` properties from the **prefab element**
(so prefab `spritecolor`, `scale` apply), then the saveable ones from the `.sub` element
(`submarine-format.md` §3.3).

| Attribute | Notes |
|---|---|
| `rect` | as for structures |
| `Rotation` | degrees, wrapped to (−180, 180]; ignored if the prefab forbids rotating |
| `Scale` | clamped to [`minscale`, `maxscale`] |
| `SpriteColor` | colour |
| `SpriteDepth` | override clamped to [0.001, **0.9**] for items (so prefab depths above 0.9 become 0.9 for every item loaded from a `.sub`; confirmed in `Humpback.sub`: no saved item depth above 0.9) |
| `flippedx`, `flippedy` | applied with force after the properties; the item's rotation is negated by each flip and then restored to the saved value; the sprite flips only if sprite `canflipx`/`canflipy` |
| `conditionpercentage` | condition (broken sprites) |
| `HiddenInGame` | editor: colour × 0.5; game: hidden |
| component elements (`<LightComponent …/>`, `<Wire nodes=…/>`, `<Door IsOpen=…/>`, `<Turret …/>`, …) | §4.8; matched to the item's components **including nested ones** (e.g. a turret's light) and every attribute naming a component property is applied, saveable or not (`submarine-format.md` §3.3.2) |
| `<Holdable attached="…">` | attached holdables have no physics body (drawn like static items) |
| `<upgrade identifier=… level=…/>` | upgrade decorative sprites |

### 4.5 Active sprite

Chosen when the item is created and whenever its state changes:

1. If the item has a `Holdable` that is attached: the first `<ContainedSprite>` with
   `usewhenattached="true"`.
2. Else if the item is inside a container: the first `<ContainedSprite>` whose allowed
   identifiers contain the container's identifier or whose allowed tags meet the
   container's tags.
3. Else the main sprite, unless a broken sprite applies: walk the broken list in order,
   skip fade-in sprites, and pick the first sprite whose `maxcondition` ≥ the display
   condition (condition as a percentage of the max condition divided by the repair
   upgrade multiplier, i.e. of the unupgraded max condition; 0 if "fake broken"). (The original also compares with the `maxcondition` of list entry 0 because
   of an index typo; that comparison is redundant except when entry 0 is a fade-in sprite,
   where it can select a later sprite early — reproduce.)

At draw time, if the display condition is below the item's **absolute** max condition
(quirk: a percentage compared with an absolute value):
- each fade-in broken sprite gets alpha `1 − (cond − m0)/(max − m0)` where `m0` is entry
  0's `maxcondition` (0 for entry 0 itself) and is used if the alpha is in (0, 1] (the last
  such sprite wins);
- the first non-fade-in sprite with `maxcondition` ≥ condition replaces the active sprite
  and its `offset` × scale replaces the draw offset.

At full condition a broken sprite shows only if its `maxcondition` is 100.

### 4.6 Drawing an item

Colour: instance colour (or the contained item colour, §4.1); × 0.5 if hidden in game
(editor). Depth `d`: §5.2. The active sprite's effects are temporarily XORed with the
instance sprite flips.

- **No body, or a static body**:
  - **Resizable** prefab: tiled draw over the rect (top-left = rect top-left), target =
    rect size, texture scale = instance scale, **no rotation**, start offset 0, colour, the
    combined flips. A fade-in broken sprite is tiled on top with alpha and depth
    `d + (its depth − active depth − 0.000001)` clamped to [0, 0.999]. Decorative sprites
    then use the tiled form too (§4.7).
  - Otherwise: simple draw at the rect centre (+ broken offset), origin = sprite origin
    mirrored on each flipped axis (`origin.x → source width − origin.x`), rotation = item
    rotation, uniform scale = instance scale, combined flips. Fade-in sprite as above but
    simple-drawn. Then decorative sprites with rotation `−ρ`.
- **Dynamic body, enabled**: drawn at the body's position and rotation, mirrored by the
  body direction (instance flips are not used); in a resting sub this is a loose item
  lying where its rect says. Rotation of a freshly created body: UNVERIFIED (assume 0).
  Held items are out of scope.
- **Dynamic body, disabled** (e.g. a connected wire, an item inside a container): no main
  sprite, no decorative sprites; drawable components still draw.
- Upgrade decorative sprites (if the instance has upgrades): like decorative sprites but
  with the item colour and the active sprite's effects.
- Finally every drawable component draws (§4.8), in **reverse** order of the component
  list, with the item depth `d` passed in.

### 4.7 Decorative sprites

Attributes (besides the sprite ones of §2.2):

| Attribute | Default | Meaning |
|---|---|---|
| `offset` | 0,0 | offset from the entity position, world pixels × entity scale (Y up) |
| `randomoffset` | 0,0 | ± random part per axis |
| `offsetanim` / `offsetanimspeed` | `None` / 0 | `None`, `Sine`, `Noise`, `Circle` |
| `rotation` | 0 | degrees |
| `randomrotation` | 0,0 | range in degrees (lerp by a random factor) |
| `rotationspeed` | 0 | degrees/s |
| `rotationanim` | `None` | `None`, `Sine`, `Noise` |
| `scale` | 1 | clamped 0–10 |
| `randomscale` | 0,0 | range; replaces `scale` if non-zero |
| `scaleanim` / `scaleanimspeed` / `scaleanimamount` | `None` / 0 / 0,0 | |
| `fliphorizontally`, `flipvertically` | false | extra flips |
| `color` | white | multiplied with the entity colour |
| `blinkfrequency` | 0 | blinking (animated, not at rest) |
| `randomgroupid` | 0 | random group (below) |
| children `<IsActiveConditional>`/`<Conditional>`, `<AnimationConditional>` | | property conditions |

Rules:
- A `<DecorativeSprite>` without a `texture` creates no sprite but still takes part in its
  random group (an "empty" choice).
- **Random groups**: sprites with group id > 0 form a group in document order; only the
  sprite at index `entity ID mod group size` is active (the empty entries count). Group 0
  sprites are all candidates. The runtime entity ID comes from the `.sub` ID remapping
  (`submarine-format.md` §4; for the first sub loaded with compact ids 1…N it equals the
  file id).
- A sprite is active only if all its active conditionals hold for the entity (item
  properties or component properties; for structures, conditionals naming an item
  component are false). For items they are evaluated in the constructor, before the `.sub`
  values are applied, so the resting picture uses the **prefab defaults** (full condition,
  default component values); in the game the first tick re-evaluates them
  (`item-sprites.md` §4.3; runtime animation and switching: that spec).
- `ContainedSprite` behaviour: if the active contained sprite says `HideWhenVisible`, all
  decorative sprites are inactive; if any contained sprite with `HideWhenNotVisible` is not
  the active sprite, all decorative sprites are inactive.
- **Resting values** (all animation states 0):
  - offset: `None` or speed 0 → `offset`; `Sine` → 0; `Circle` → (`offset.x`, 0);
    `Noise` → `offset ⊙ (noise − 0.5)`; plus `randomoffset ⊙ r` with `r` random in [−1, 1]
    per axis; rotated by the entity rotation passed in (if |rotation| > 0.01).
  - rotation: `None` → `rotation`; `Sine` → 0; `Noise` → `rotation × (noise − 0.5)`; plus
    lerp(`randomrotation`, random factor).
  - scale: base (`scale` or lerp(`randomscale`, random factor)); `Sine` keeps it; `Noise`
    multiplies by `1 + amount × (noise − 0.5)`.
  - The random factors use an unsynchronised RNG and the noise uses a cached Perlin table:
    **not reproducible** between runs. Abyssal: derive them deterministically from the
    entity ID; parity tests must avoid random/noise decorative sprites.
- Drawing (items, non-resizable): offset (computed with rotation `±ρ`, sign flipped when
  exactly one flip applies) × scale, mirrored on flipped axes (if the prefab sprite can
  flip) together with the origin (`origin → size − origin` on that axis) and a flip effect;
  position = entity position + offset; rotation = `−ρ_passed` + decorative rotation;
  scale = decorative scale × entity scale; effects = mirror flips XOR decorative flips;
  colour = decorative colour × entity colour; depth = `d + (decorative depth − active
  sprite depth)` (not clamped).
- Drawing (items, resizable): tiled over the rect shifted by the offset, texture scale =
  entity scale, no rotation, depth min(…, 0.999).
- Structures: §3.6 step 4.

### 4.8 Components that draw in the resting state

Only components implementing the drawable interface draw; the list below covers those
that change the static picture. Each takes the item depth `d`.

#### LightComponent

Prefab/instance attributes ("saved" = written by the game; **any** of them present in the
`.sub` component element wins over the prefab when loading, `submarine-format.md` §3.3.2;
a light nested in another component, e.g. inside `<Turret>`, is matched the same way):
`range` (100, clamped 0–4096, saved), `lightcolor` (white, saved), `castshadows` (true,
saved), `drawbehindsubs` (false, saved), `ison` (false, saved), `flicker`,
`flickerspeed`, `pulsefrequency`, `pulseamount`, `blinkfrequency`, `lightoffset` (0,0,
pixels × scale, mirrored with flips, rotated with the item), `lightspritescale` (1),
`alphablend` (true), `powerconsumption`, `minvoltage`, `isactiveconditional…`. Children:
`<Sprite>`/`<LightSprite>` (light sprite, no texture folder; optional `alpha` overrides the
sprite alpha), `<DeformableSprite>`, `<LightTexture>` (light map texture; default
`Content/Lights/pointlight_bright.png` when its `texture` is empty), `<Conditional>`.

- The light itself goes to the light map (`world-rendering.md` §4; not a sprite pass).
- The light sprite is drawn in the sprite pass when `alphablend` is true and a light
  sprite exists, and only if the item's body is absent or enabled, brightness > 0, `ison`
  and the light is enabled: simple draw at the item body's draw position when the item has
  a body (no offset then), else at item position + transformed `lightoffset`
  (`light-component.md` §9.4),
  colour = light colour × brightness (alpha replaced by the sprite `alpha` if given),
  origin mirrored by the light sprite effects, rotation = minus the light rotation, scale =
  item scale × `lightspritescale`, effects = item sprite flips, depth `d − 0.0001`.
- Brightness in a resting sub: lights with power consumption, conditionals, on-active
  effects, a body or a turret stay at brightness 0 until simulated, so their light sprite
  is **not drawn** in the editor; simple unpowered always-on lights get brightness 1 at
  load. (Derived; UNVERIFIED: compare with an editor screenshot.)
- Lights inside containers that hide items, or belonging to wearables that are not worn
  (always the case in a resting sub), are off. Runtime rules: `light-component.md` §5.3.

#### Wire

- Attributes: `Width` (0.3, saved), `UseSpriteDepth` (false), `HiddenInGame`; child
  `<WireSprite>` (no folder). Default sprite: `Content/Items/Electricity/signalcomp.png`,
  source rect `970,47,14,16`, origin 0.5,0.5, depth **0.855** (constants of the original).
- Nodes: the `.sub` component attribute `nodes="x;y;x;y;…"` (floats, invariant culture;
  bad numbers → 0; an odd trailing value is ignored), in submarine coordinates. A section
  joins each pair of consecutive nodes.
- Each section is a quad from node A to node B, total thickness `Width × source height`,
  with the whole source rect stretched along the length (no tiling), colour = item sprite
  colour, depth = (`UseSpriteDepth` ? item sprite depth : wire sprite depth) + (ID mod 100)
  × 0.000001.
- Unconnected ends of a wire that is not being dragged get a short hanging stub (animated;
  at rest: a 50-pixel orange line at width 0.2 plus 70% of it in the wire colour, slightly
  swinging with time — draw it pointing straight down at rest).
- The wire item's own sprite is not drawn (its body is disabled once connected).
- Wires are not culled by the item rect; their visibility uses the node extents.

#### Door

- Children: `<Sprite>` (door leaf), `<WeldedSprite>`, `<BrokenSprite>` (`scale`, `fade`);
  bare names get the item folder. Attribute `horizontal` (false) chooses the opening axis;
  instance state `IsOpen` (false, saved) and `Stuck` (0..100, saved).
- Resting open state = 1 if `IsOpen`, else 0. A fully open door draws no leaf.
- Leaf position: horizontal doors at (rect left, rect vertical centre), shifted right by
  leaf width × scale × openness when flipped in X; vertical doors at (rect horizontal
  centre, rect top), shifted down when flipped in Y. The source rect is cut by the
  openness along the axis. Drawn with the leaf sprite's origin, item scale, item flips,
  colour = item colour (if there is no broken sprite, colour × condition ratio, alpha
  forced to 255), at the leaf sprite's **own depth** (no tie-breaker, not relative to the
  item).
- Broken sprite: drawn over the leaf when health is below the repair threshold, scaled
  along the axis by damage if `scale`, alpha by damage if `fade`.
- Welded sprite: drawn at the rect centre with alpha `Stuck/100` when `Stuck` > 0, at its
  own depth.
- The item's main sprite (door frame) and decorative sprites draw as usual (§4.6).

#### ItemContainer

- Contained items draw only if `hideitems` is false (default **true**) and the container
  has no disabled body.
- Attributes: `itempos` (0,0; pixels from the container sprite's top-left, Y up, × scale),
  `iteminterval` (0,0), `itemsperrow` (100), `itemsuseinventoryplacement` (false: slot =
  order of drawing; true: slot = inventory index), `containedspritedepth` (−1),
  `containedspritedepths` (per-slot list), `itemrotation` (degrees; only affects contained
  items **with** bodies; body-less contained items draw unrotated). `<Containable>` rules
  may give `hide`, `itempos` and `rotation` per matching item.
- Position for a body-less container: `itempos` × scale, mirrored inside the rect on
  flipped axes (with the interval), added to the rect top-left, rotated about the item
  position by `−ρ`. Slot `i`: if both interval components are non-zero, grid
  (`i mod itemsperrow`, `i div itemsperrow`); else `i × (interval x, interval y)`. A
  per-item `itempos` replaces this (same flip/rotation handling).
- Each contained item: simple draw of its active sprite with origin mirrored on flipped
  axes, rotation = minus its body rotation (0 without body), its own scale, flips of the
  root container (only if the root can flip the sprite), colour = its sprite colour, depth
  `d + (csd − container sprite depth) / 10000` where `csd` = per-slot depth, else
  `containedspritedepth` if ≥ 0, else the contained item's sprite depth. Its decorative
  sprites follow; nested containers recurse with the new depth.
- Draw order of contained items: by inventory slot.
- Contained items are not drawn on their own (in game they are culled; in the editor
  their bodies are disabled). Body-less contained items might also draw themselves in
  the editor (the editor does not cull): UNVERIFIED; Abyssal draws contained items only
  through their container.
- Drawing contained items needs the inventory contents from the `.sub` (container
  component `contained` attribute, `submarine-format.md` §6.3).

#### Ladder

`<BackgroundSprite>` (no folder): tiled draw with top-left = (item centre x − (rect width
div 2) × scale, item top) − background origin × scale (quirk: the rect width is already
scaled, so scale is applied twice horizontally), target = (background source width ×
scale, rect height), texture scale = item scale, colour = item colour, depth = item depth
+ **0.05**.

#### Turret

- Children read here: `<BarrelSprite>`, `<RailSprite>`, `<BarrelSpriteBroken>`,
  `<RailSpriteBroken>`, `<ChargeSprite>`, `<SpinningBarrelSprite>` (no folder); attributes
  `barrelpos` (pixels from the item's top-left, × scale), `rotationlimits` (degrees,
  saved), `hidebarrelwhenbroken`; instance `BaseRotation` = item rotation. Instance values
  in the `.sub` `<Turret>` element (`BarrelPos`, `RecoilDistance`, `Reload`, …) replace the
  prefab's (`turrets.md` §2.1).
- Resting barrel rotation = midpoint of the rotation limits (radians). Barrel position =
  `barrelpos × scale` rotated about the rect centre by the item rotation, from the rect
  top-left.
- Rail sprite: drawn at the barrel position with rotation = barrel rotation + π/2, item
  scale, no flips, item colour, depth = item sprite depth + (rail depth − item main sprite
  depth). Barrel sprite: same, minus the recoil offset (0 at rest). Broken variants replace
  them at condition 0; nothing is drawn at condition 0 with `hidebarrelwhenbroken`.
- Charge and spinning barrel sprites: animated; at rest charge ratio 0 (draw at their
  configured offset/rotation for ratio 0); spinning barrels: not in phase 3.
- Note the depth here uses the item's sprite depth without the tie-breaker.

#### Other drawables (not in phase 3 unless noted)

- `ItemLabel`: draws text on the item (visible in the static picture; needs world text
  rendering) — later.
- `PowerContainer`: charge indicator rectangle when charge > 0 (saved charge) — later.
- `Engine`: optional `<PropellerSprite>` sprite sheet (frame 0 at rest); vanilla has none.
- `ElectricalDischarger`, `Rope`, `Holdable` aim preview, `Repairable` debug text:
  animated or debug only.
- `MotionSensor`, `WifiComponent`, `TriggerComponent`: editor overlays for selected items
  only.
- `Planter`: the plants in its slots (vine, decay overlay, flower and leaf sprites at
  depths `d` + 0.01…0.04 with a per-vine bias) and a draw size from the vine grid:
  `growables.md` §14. Saved plants appear in the static picture.

## 5. Draw order and depth

### 5.1 Sort mode

- Map passes use sprite batches in **back-to-front** mode: each sprite's sort key is
  minus its depth, and the batch sorts with an **unstable** sort before drawing. Larger
  depth = drawn first (further back). Sprites with equal keys come out in an undefined
  order.
- There is no depth buffer: a later batch is always on top of an earlier one, whatever the
  depths.
- Depth values are not clamped by the batch (derived values slightly outside [0, 1] still
  sort normally).

### 5.2 Entity draw depth and tie-breakers

To keep equal depths from fighting, each entity's base depth is nudged:

`draw depth = min(1, base + (texture sorting key mod 100) × 0.000001 + (entity ID mod 100) × 0.0000001)`

- Structures: base = `SpriteDepth` override if set, else the prefab sprite depth; texture
  of the prefab main sprite.
- Items: base = `SpriteDepth` (override or active sprite depth) + depth offset (0 at rest;
  dropped holdables use `spritedepthwhendropped`, default 0.55, via this offset); texture
  of the active sprite.
- The texture sorting key is a global counter incremented for every texture object the
  process creates, so it depends on load order and is **not reproducible**. Abyssal uses
  its own deterministic texture index (e.g. order of first use while loading prefabs);
  parity tests must not depend on ties closer than 0.0001.
- Wires use their own formula (§4.8); doors, welded sprites and turret parts use raw
  depths.

### 5.3 Back and front entities

| Entity | Drawn in the back pass ("below water") if | Drawn in the front pass if | Damage pass |
|---|---|---|---|
| Item | it has a sprite and `SpriteDepth` > 0.5 (or it is in a character inventory) | not drawn in the back pass (wiring-mode exceptions only in the editor) | — |
| Structure | (sprite and `SpriteDepth` > 0.5) **or** it has a background sprite | no sprite or `SpriteDepth` ≤ 0.5, **and** not a damageable wall | walls: `body` and not `platform` |

- An item draws **everything** (sprite, decorative sprites, components) in whichever pass
  it belongs to, regardless of the parts' own depths.
- A structure draws its background sprite and drop shadow only when called for the back
  pass; its main and decorative sprites only in the pass where "back" equals
  (effective depth > 0.5).
- So: a wall with depth ≤ 0.5 draws its background in the back pass and its main sprite in
  the damage pass; a non-wall structure with depth ≤ 0.5 and a background draws the
  background in the back pass and the main sprite in the front pass.

### 5.4 Sub editor passes (phase 3 target)

`world-rendering.md` §3.6 describes the editor frame; this section adds the exact entity
predicates of each batch.

All batches: back-to-front, non-premultiplied, camera transform, default sampler. The
editor does not cull: every entity of the map entity list is offered to each pass.

1. Clear with the editor background colour (player setting, default **13, 37, 69**).
2. Batch A: back-pass draw of **structures** with `SpriteDepth` ≥ 0.9 **or** a background
   sprite (that also qualify for the back pass).
3. Batch B: back-pass draw of every non-structure and every structure with
   `SpriteDepth` < 0.9 (that qualifies for the back pass); then hull painted colours at
   depth 0.8 (hulls are core entities, not this spec).
   - Structures with a background sprite and depth < 0.9 are in **both** A and B, so
     their background (and drop shadow, and the main sprite if depth > 0.5) is drawn
     twice; the semi-transparent shadow is therefore applied twice. Reproduce.
4. Batch C: damage pass for walls (front-pass call, no damage shader in the editor), i.e.
   the main and decorative sprites of walls with depth ≤ 0.5.
5. Batch D: front-pass draw of front entities; then editor overlays (placement preview,
   selection, the editor grid lines at depth 0, i.e. front-most within batch D — not
   part of the picture; the 0.6-depth grid is the small attach/wire placement grid of
   holdables and wires, not the editor grid; `sub-editor/01-screen.md`).
6. If editor lighting is on: the light map multiplied over the screen
   (`world-rendering.md` §3.6, §4.5; editor ambient light 3,3,3,3 or the level's ambient
   colour).

### 5.5 Game screen passes (for later phase 3 steps)

Authoritative: `world-rendering.md` §3.1–3.2. The entity-related parts, in order:

1. Render target "map": clear transparent; batch of back-pass structures with depth ≥ 0.9
   or a background (outposts marked "draw behind subs" excluded) — this is what LOS
   reveals behind walls.
2. Render target "damageable": clear transparent; walls in the damage pass with the
   damage stencil shader (deferred order = descending tie-broken depth; linear-wrap
   sampler).
3. Light map rendering (uses the damageable target as occluders).
4. Render target "background": level background (or a fixed clear colour 11,18,26 without
   a level), back structures of "draw behind subs" outposts, in-water particles behind subs
   (alpha, then additive), then the "map" target composited on top.
5. Render target "map" again: the background target copied in, then one back-to-front
   batch with every back-pass non-structure and structure with depth < 0.9, hull painted
   colours (0.8) and non-deformable characters; then deformable characters and late
   characters (deferred); level front.
6. Water: the map target copied to a water target with in-sub alpha particles; then
   out-of-water particles (alpha, additive) onto the map target; water and air are
   rendered into the final target.
7. Final target: the damageable target composited, then one back-to-front batch of the
   front pass; additive in-sub particles and electrical discharges; light map multiplied;
   character front parts; LOS shader using the background target; grain and HUD.

### 5.6 Derived depths summary

| Part | Depth |
|---|---|
| structure main tiles | `d` (§5.2) |
| structure background | max(tie-broken background depth, `d` + 0.000001) |
| structure drop shadow | (`d` + background depth) / 2 |
| structure decorative | min(`d` + decorative − prefab sprite depth, 0.999) |
| item main | `d` |
| item fade-in broken | `d` + broken − active − 0.000001, clamped [0, 0.999] |
| item decorative | `d` + decorative − active sprite depth (tiled: min(…, 0.999)) |
| contained item | `d` + (csd − container sprite depth) / 10000 |
| light sprite | `d` − 0.0001 |
| ladder background | `d` + 0.05 |
| turret rail/barrel | item `SpriteDepth` + part − item main sprite depth |
| door leaf / broken / welded | the sprite's own depth |
| wire sections | wire depth + (ID mod 100) × 0.000001 |

### 5.7 Notes for Abyssal's renderer

- Reproduce the batch boundaries of §5.4 exactly (they decide what covers what), and sort
  inside a batch by descending depth; break ties by a stable, deterministic key (entity
  order, then part order) rather than the original's undefined order.
- The tiled draw (§2.8) can be done on the GPU with a repeating sampler, but the edge
  truncation to whole texels must match the CPU description for pixel parity.
- Colour multiplication is per channel in 8 bits (`colour × 0.5` halves alpha too) and
  blending is non-premultiplied.

## 6. Out of scope: simulation data

Needed in later phases, not for drawing: structure `body`, `bodywidth`/`bodyheight`/
`bodyoffset`/`bodyrotation` (physics shape), `platform`, `stairdirection`/`stairangle`,
`health`/`minhealth`/`indestructibleinoutposts`, `castshadow` (LOS hulls, max 1024-pixel
pieces), `noaitarget`, `damagesound`/`damageparticle`, `allowattachitems`, upgrades;
item `<Body>`, `<Price>`, `<Deconstruct>`, `<Fabricate>`, `<PreferredContainer>`,
`<Trigger>`, `<LevelResource>`, `<SuitableTreatment>`, `<SkillRequirementHint>`,
`<SwappableItem>`, `<Upgrade>`, every component's simulation properties and status
effects, `interactdistance`, `impactsoundtag`, stack sizes, `isshootable` and other AI
priorities, `health` and damage flags, commonness, `cargocontaineridentifier`.

`cargocontaineridentifier` (string, default `metalcrate`) is used by
`initial-supplies.md` §5.3. The legacy attribute `cargocontainername` is **not** mapped
to anything: its presence on an item prefab element (after variant merging) is a content
error ("cargo container should be configured using the item's identifier"), which fails
the package (`content-packages.md` §6.3), and the value is otherwise ignored, so the item
keeps `cargocontaineridentifier` or its default. No vanilla or Home & Harbor item uses it.

## 7. Survey of vanilla data (1.15.40.0, Vanilla + Home & Harbor)

Measured with a throw-away script over every `Item`/`Structure` file listed by
`Vanilla.xml` and the DLC `filelist.xml` (raw XML, before variant merging).

- Files: Vanilla 79 item + 5 structure files; DLC 37 + 1. Roots: `Items` (114 files),
  `items` (1), a single `Item` root (1); all structure files use `prefabs`.
- Prefab elements: items 1,335 vanilla + 337 DLC (23 DLC overrides, 266 variants in total
  — 156 vanilla, 110 DLC —, 31 legacy-category items of which 22 have no identifier,
  181 `hideinmenus`); structures 1,359 vanilla + 162 DLC (75 legacy-category, 5
  `hideinmenus`, 0 variants, 0 overrides).
- Element names: items mostly `Item` (1,517) plus `banditprops`, `decal`, `monsterscums`,
  per-item names in medical files; structures: `fin` 258, `OpDeco` 235, `sshellA` 167,
  `Structure` 151, `ventilation` 107, `label` 92, `shellA` 82, `structure` 48, … (dozens of
  names).
- Top-level `<Sprite>` attributes, items: `texture` 1563, `sourcerect` 1542, `depth`
  1475, `origin` 1341, `premultiplyalpha` 338, `name` 166, `canflipx` 55, `canflipy` 24,
  `sheetindex`/`sheetelementsize` 20, `scale` 11, `offset` 7, `color` 2, `alpha` 1,
  `limb` 1. Structures: `texture` 1522, `sourcerect` 1522, `depth` 1519, `origin` 1402,
  `premultiplyalpha` 532, `canflipx` 21, `fliphorizontal` 8, `spritecolor` 6,
  `horizontal` 4. Case variants seen across all sprite elements: `SourceRect` (13),
  `FlipHorizontally`, `depthLimb`, `CanBeHiddenByOtherWearables`.
- `sheetindex`: 20 item main sprites (~1.3%), no structure sprites (124 sprite elements
  in total use it, mostly wearables).
- `<BackgroundSprite>`: 324 structures (`color` 212, `sourcerect` only 141 — the rest
  copy the main rect; depths mostly 0.85 or 0.9).
- `<DecorativeSprite>`: 512 elements in 152 items, 133 in 17 structures; 218 use
  `randomgroupid`, 120 have conditionals, 122 are animated.
- `<BrokenSprite>` in 102 items (157 elements), `<ContainedSprite>` in 47, `<InventoryIcon>`
  in 528, `<UpgradePreviewSprite>` 56, `<MinimapIcon>` 13; structures with `<Light>` 9.
- Components: `LightComponent` in 397 items (376 light sprites, 79 `<LightTexture>`,
  `drawbehindsubs` 45), `ItemContainer` 321 (`hideitems` 235 explicit, `itempos` 73,
  `containedspritedepth` 60, `containedspritedepths` 5), `Door` 37, `Turret` 28, `Wire` 14
  (5 custom `<WireSprite>`), `Ladder` 3, `ItemLabel` 3, `PowerContainer` 12, `Engine` 9
  (no propeller sprites), `Holdable` 487, `<Body>` 793.
- Depths: most common main sprite depths — structures 0.985 (263), 0.1 (249), 0.97
  (178), 0.98 (140), 0.85 (120); items 0.55 (279), 0.6 (250), 0.8 (213), 0.97 (206), none
  given (88, default 0.001).
- Texture paths: 357 distinct texture files; 4,476 references rooted at `Content/`, 904
  `%ModDir%`, 1,317 bare file names (all in places that prepend a folder: wearables 877,
  doors, item sprites). No structure main or background sprite uses a bare name.
- Problems: 11 references with a trailing space (`EngineerColonyModule.png `, §2.5),
  167 references with wrong case. No missing texture once those are handled.
- `.sub` check (`Humpback.sub`): every `<Structure>` and `<Item>` element carries
  `SpriteDepth`, `SpriteColor`, `Scale`, `Rotation`, structures also `TextureScale`,
  `TextureOffset`, `UseDropShadow`, `DropShadowOffset`; saved item depths never exceed
  0.9; structures show editor-tweaked depths such as 0.101, 0.851, 0.981.

## 8. Test plan

Fixtures are hand-written minimal XML and tiny PNGs made by us (`crates/*/tests/fixtures/`).

### 8.1 Loading (unit tests, no install)

1. Element dispatch: `<Items>` with `<Item>`, `<Widget>` (another prefab name), nested
   `<Override>`, `<Clear>`; `<prefabs>`/`<Structures>` for structures; a nested
   `<Structures>` inside an item file is an item.
2. Identifiers: explicit, legacy generated (`legacyitem_…`, `legacystructure_…`), empty
   non-legacy → package error.
3. Duplicates and overrides by package index (reuse `content-packages` fixtures).
4. Item variants: attribute replace, `*`/`+` arithmetic, n-th child matching, `<clear/>`,
   `<clearall>`, own bare texture rewritten only if the file exists, inherited bare
   texture resolved against the parent folder, cross-package `%ModDir%` rewrite.
5. Structure with `variantof` is loaded standalone.
6. Tags (structure empty tag, `wall` for bodies; item `light` tag), aliases (item name
   alias, structure name not an alias).
7. `.sub` lookups: item by identifier, by legacy name, by alias of the name, by identifier
   in aliases (case-sensitive miss); structure by identifier only (alias not used).

### 8.2 Sprites (unit tests)

1. Source rect from `sourcerect`, from `sheetindex` (wins over `sourcerect`), missing →
   whole texture for lazy sprites; one-zero-component case kept.
2. Origin relative → pixels; `size` relative; depth clamp (0 → 0.001, 1 → 0.999).
3. Texture path: bare name with/without folder per element kind, `%ModDir%`, backslash
   "bare" quirk, trailing space trimmed, case-insensitive match.
4. Tiled draw: golden list of emitted quads (source slice, position, scale, flip) for:
   exact multiple, partial last tile, start offset, texture scale 0.5 and 2, flip X, flip
   Y, both, rotation 90°, truncation of the last tile with a fractional scale.

### 8.3 Drawing logic (unit tests on draw lists, no GPU)

1. Structure: background + shadow + main with depths from §5.6; drop shadow direction
   for walls left/right/above/below the origin; rotation sign with instance and prefab
   flips; texture offset wrap; old-sub offset conversion with hand-computed values.
2. Item: rotation, origin mirroring on flip, resizable tiled without rotation, broken
   sprite selection including the list-insertion and index quirks, fade-in alpha.
3. Decorative sprites: random group by entity ID, conditionals, resting values for each
   animation type (with deterministic random factors).
4. Components: wire quad geometry and depth, door leaf at openness 0 and 1, container
   slot positions (grid and line, flips, rotation, per-slot depths), ladder quirk, turret
   barrel at the midpoint of the limits, light sprite only for unpowered lights.
5. Pass assignment: the table of §5.3 for each case, the A/B duplication of background
   walls, batch order A → B → C → D.

### 8.4 Parity with the original (ignored tests, install needed)

1. Load every vanilla and DLC item/structure prefab with zero errors; counts equal §7.
2. Screenshot parity: render chosen vanilla subs (e.g. `Humpback.sub`, `Dugong.sub`)
   with Abyssal at a fixed camera and compare with screenshots of the original's sub
   editor (lighting off, same zoom, same background colour), under Wine. Tolerances: DXT5
   if compression was on, ±1 pixel on odd-size structures, decorative sprites with random
   or noise parameters masked.
3. Small hand-made test subs (our own `.sub` fixtures) exercising one feature each
   (flipped and rotated walls, texture offsets, doors open/closed, containers with
   visible items, wires, turrets), compared the same way.

## 9. Open questions and UNVERIFIED items

1. Light sprites in the editor: are powered lamps really drawn without their light sprite
   (brightness 0) in the resting editor view? Verify with an editor screenshot (§4.8).
2. Runtime entity IDs: `submarine-format.md` §4.3 gives offset 1 for the first sub; the
   editor load path should be checked to use the same offset (random decorative groups
   and depth tie-breakers depend on it).
3. Body-less contained items possibly drawn twice in the editor (§4.8 ItemContainer).
4. Rotation of freshly created dynamic bodies of loose items (§4.6); assume 0.
5. Trailing-space texture paths on Windows (§2.5).
6. Collection order used by alias lookups (§1.7) when several prefabs share an alias.
7. Decision for the user/renderer: deterministic tie-breaker instead of the original's
   texture-creation counter and unstable sort (§5.2, §5.7) — proposed as above.
8. Legacy structure lookup by localized name (§1.7): does it ever matter for subs in use?

## 10. Implementation status (Abyssal)

Implemented: registries in `crates/abyssal-content/src/prefabs/` (dispatch, legacy
identifiers, overrides and `<Clear>`, item variants with the XML merge in
`crates/abyssal-xml/src/variant.rs`, variant texture folders, aliases, `.sub` lookups);
drawing in `crates/abyssal/src/view/scene.rs` and `tiling.rs` (§2.8 tiling, §3.6
structures with background sprites and drop shadows, §4.6 items, §4.7 decorative
sprites with deterministic random factors, §4.8 lights, wires, doors, containers,
ladders, turrets, §5 pass assignment incl. the A/B duplication). Ignored test
`abyssal-content/tests/real_install.rs`: every vanilla and DLC prefab loads without
errors and every main sprite texture resolves (1,651 items, 1,521 structures).

Contained items with a body are drawn rotated by the container's `itemrotation` (§4.8;
the container's own rotation is added, UNVERIFIED).

Decisions (ADR 0010): ties are broken with a deterministic texture index (§9 item 7);
switched-on lights are drawn as powered in the submarine view (§4.8 brightness note).

Items whose picture can change at runtime (pickable, bodies, animated or conditional
decorative sprites, broken and contained sprites, containers that show contents,
battery indicators) are drawn per frame instead (`item-sprites.md`, status there),
including fade-in broken sprites, conditionals evaluated against the simulation and the
`<ContainedSprite>` decorative behaviour; the static resting picture above remains for
the other items.

Not yet: upgrade decorative sprites, hanging wire ends, welded door sprites, item
labels, `usecontainedspritecolor`, old-light halving, the editor pass path (§5.4 batch
order is used inside the game-screen passes instead).
