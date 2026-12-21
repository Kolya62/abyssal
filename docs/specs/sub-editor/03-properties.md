# Sub editor, part 3: properties, linking, opened items, wiring panel, assemblies (behaviour spec)

Part 3 of the sub editor spec; index: `docs/specs/sub-editor/README.md`. Describes the
**property panel** of the sub editor (the frame on the right that lists the editable
properties of the selected entity and of each of its item components): which properties
it shows, in which order and under which labels, the field editor for every value type,
the text picker, the colour picker, multi-selection editing and the undo entries it
produces; the item and structure panels (extra rows, buttons, container tags, required
items); component overlays tied to properties (turret rotation limits); **linking**
entities (Space + click); **opening items** in the editor (item interfaces, container
contents editing with the dummy character, planters); the **wire picker panel** of
wiring mode (delta on `wiring.md` §9); **item assemblies** (file format, listing,
placement, inventory placement, paste, saving, deleting); and the circuit box deltas.
It also gives the in-game variant of the same panel (the "in-game property editor" hook of
`machine-interfaces.md` §17). Written in our own words; no code copied. "Derived" =
follows from reading the reference source; nothing here has been traced in the running
game yet (§UNVERIFIED says how).

Target: game version 1.15.40.0, reference commit 0ff1b79.

**Not here** (owned elsewhere, linked):

- Screen layout, top bar (incl. the linked-sub drop-down, which hands its choice to part
  04), entity menu and its entries, modes, dummy character creation, master key table,
  file-drop dispatch: `01-screen.md`, `05-sub-info-and-load.md` §(file drop).
- Placement, selection (incl. the highlight set and door/gap companions), moving,
  flipping (incl. what the Mirror buttons do, §7.3 there), the transform widget, the
  `Scale`/`Rotation` setter rules, copy/paste, items into an opened container from the
  entity menu (§2.5 there), "Paste item assembly" menu entry (§10.6 there), the undo
  buffer, command types and merging (§11 there): `02-entity-editing.md`.
- Hull, gap, waypoint, spawn point and linked-sub panels and their link rules:
  `04-hulls-gaps-waypoints.md`.
- Writing `.sub`/assembly entity elements, `filelist.xml` writing, document formatting:
  `06-saving.md`; reading entities, ids and remapping: `submarine-format.md` §3, §4, §6.
- Generic GUI rules: `gui-layout.md` (GL); number input: `campaign-setup.md` §5.3–5.4;
  UI scale, `Size` children and named colours: `ui-style.md` (US) §1.4, §3, §5.1; UI
  sounds: GL §12, `audio.md`; message boxes: GL §10.10; drop-downs: GL §10.8; text
  boxes: GL §10.9; flash: GL §4.5.
- Item interfaces themselves: `machine-interfaces.md` (MI); container windows and slots:
  `inventory-hud.md` (IH), `inventory.md` (INV); wiring rules: `wiring.md`; circuit box
  view: `circuit-box.md` (CB); container tags in the container window: IH §4.5;
  preferred-container data: `initial-supplies.md` §6.

Terms introduced here (ours): **property panel** (the frame), **property list** (the
column of fields built for one object), **panel entity** (the entity the panel belongs
to), **edit object** (the entity or item component a field writes to), **opened item**
(the item the dummy character has selected in the editor), **carried open** (an item put
into the dummy's inventory so its container can be shown), **E** (the property row
height, §3.1), **s** (GUI scale, US §3).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `C/Serialization/SerializableEntityEditor.cs` (all)
- `S/Serialization/SerializableProperty/SerializableProperty.cs` (attributes, value
  setting, property discovery, deserialisation used by "reset to prefab")
- `S/Serialization/Editable/Editable.cs`, `S/Serialization/Editable/ConditionallyEditable.cs`
- `C/Items/Item.cs` (editing panel, container tag picker, HUD layout, GUI update list),
  `S/Items/Item.cs` (editable properties, `Tags` setter, reset)
- `C/Map/Structure.cs` (editing panel), `S/Map/Structure.cs` (editable properties, reset)
- `C/Map/MapEntity.cs` (panel lifetime and placement, link gesture, link drawing,
  selection hooks), `S/Map/MapEntity.cs` (links, link saving, editable properties,
  cloning, loading a list of entities)
- `S/Map/MapEntityPrefab.cs` (link permission), `C/Map/MapEntityPrefab.cs` (generic
  placement used by assemblies)
- `C/Items/Components/ItemComponent.cs`, `S/Items/Components/ItemComponent.cs` (component
  name, required items, reset)
- `C/Items/Components/Turret.cs` (rotation-limit handles), `C/Items/Components/Signal/CustomInterface.cs`,
  `C/Items/Components/Machines/Controller.cs` (panel additions), `C/Items/Components/ItemLabel.cs`
  (extra text-picker entries), `C/Items/Components/Planter.cs` (planter editor dialog)
- `S/Items/Components/**` and `C/Items/Components/**` files listed in Appendix A (editable
  property declarations)
- `C/Screens/SubEditorScreen.cs`: assembly save dialog and save procedure (≈3617–3795),
  colour picker, wiring panel, linked-sub selection, wire selection, opening/closing items,
  dummy teleport (≈4789–5222), assembly entries in the entity menu (≈1440–1520), file drop
  (≈1660–1700), editor update parts that open/close items, place into containers, commit
  property changes, draw the opened item (≈5296–5400, 6020–6760), paste assembly (≈4749)
- `C/SubEditorCommands.cs` (property command contents and description)
- `S/Map/ItemAssemblyPrefab.cs`, `C/Map/ItemAssemblyPrefab.cs`,
  `S/ContentManagement/ContentFile/ItemAssemblyFile.cs`
- `C/ContentManagement/ContentPackage/ModProject.cs`, `C/ContentManagement/ContentPackageManager.cs`,
  `S/Utils/SafeIO.cs` (invalid file name characters)
- `S/Items/ContainerTagPrefab.cs`
- `C/GUI/GUIColorPicker.cs`, `C/GUI/GUINumberInput.cs` (button visibility), `C/GUI/Widget.cs`,
  `C/GUI/GUI.cs` (component labels, dragged-prefab cursor), `C/GUI/HUDLayoutSettings.cs`
  (closing rule)
- `C/Items/Inventory.cs`, `C/Items/CharacterInventory.cs`, `C/Characters/CharacterHUD.cs`
  (editor branches only)
- `C/CircuitBox/CircuitBoxComponent.cs`, `S/Items/Components/Signal/CircuitBox.cs` (editor checks)
- `C/Utils/ToolBox.cs` (RGB → HSV), `L/Extensions/StringFormatter.cs` (camel-case label,
  number formats), `L/Utils/MathUtils.cs` (rounding), `S/Map/Entity.cs` (free id block)
- Install: `Content/ContentPackages/Vanilla.xml` (49 `ItemAssembly` files),
  `Content/Items/Assemblies/*.xml`, `Content/Items/Assemblies/Alien/*.xml`,
  `Content/Texts/English/EnglishVanillaEditorTexts.xml` and `EnglishVanilla.xml` (`sp.*`
  keys and every text key below), `Content/UI/style.xml` (`GUITickBox`, `GUITextBox`,
  `GUIButtonSmall` sizes; styles named below), `Content/ContainerTags.xml`.

---

## 1. Editable properties (data model)

### 1.1 Editability kinds

Every serialisable property of an entity or item component may carry one **editability
mark**:

| Mark | Shown in the sub editor | Shown in the in-game property editor |
|---|---|---|
| **E** (editor) | yes | no |
| **IG** (in game) | yes | yes |
| **C(cond)** (conditional) | when cond holds **and** (an editor screen is open or the mark is "anywhere") | when cond holds and the mark is "anywhere" |

Conditions (our labels; Appendix A uses them):

| Label | Holds when |
|---|---|
| `wifi-chat` | not in a multiplayer session whose server disallows linking wifi to chat (always in the editor) |
| `swappable` | the entity is an item whose prefab has a swappable-item definition (`<SwappableItem>`) |
| `rotatable` | an item with no body or a static body whose prefab allows rotating in the editor (`allowrotatingineditor`), or a structure whose prefab allows it |
| `attachable` | the entity's item has a holdable component that is attachable |
| `has-body` | a structure that currently has a body, or an item with a body |
| `body-by-default` | a structure whose prefab has a body (works for walls with collision disabled), or an item with a body |
| `pickable` | the item has a pickable component (holdables, wearables… count) |
| `server` | running as a multiplayer server — never true in the editor, so these never show there |
| `integrated-buttons` | the item's door component has integrated buttons (`hasintegratedbuttons`) |
| `toggle-controller` | the item's controller is a toggle and the item has a connection panel |
| `has-panel` | the item has a connection panel |
| `impacts` | the item prefab has `receivesubmarineimpacts` |
| `turret` | the item has a turret component |

A conditional mark is editor-only unless Appendix A says "anywhere". A component's
"conditional" check looks at the component itself or, through its item, at the item's
first component of the needed kind.

### 1.2 Attributes of a mark

| Attribute | Default | Used by |
|---|---|---|
| int range | −2³¹ … 2³¹−1 | int fields, point fields |
| float range | −f32::MAX … f32::MAX | float and vector fields |
| decimals | 1 | float/vector display |
| step | 0 (= number-input default, `campaign-setup.md` §5.4) | float/vector ± buttons |
| force ± buttons | off | float/vector fields |
| max length | none (only > 0 counts) | string fields |
| component labels | none (default X, Y, Z, W) | vector/point fields; text keys |
| fallback text tag | none | label lookup (§2) |
| read-only | off (no vanilla sub-editor property uses it) | bool/int fields (§3.2) |
| transfer to swapped item | off | item swaps (`submarine-format.md` §3.3.2) |

The serialisation declaration of the same property supplies: the default value (dims, §3.3),
"saveable", "always use instance values", a description (tooltip fallback, §2) and an
optional **translation text tag** prefix (enables the text picker, §3.6). A property can
also carry a **header** (a text key) that starts a titled group (§1.3).

### 1.3 Which properties, in which order

- The list for an object = its properties with an editability mark admitted by §1.1 for
  the current screen.
- **Order**: declaration order of the object's kind, **most specific kind first**, then
  each more general kind in turn (e.g. turret → powered device → any component; item →
  any map entity). A property redefined by a more specific kind (items and structures
  redefine `Scale`) appears once, at the more specific kind's position, with the general
  kind's mark. Appendix A lists every kind in this order (**UNVERIFIED** 1).
- **Headers**: walk the list in order keeping a "current header" (initially none); a
  property with a header sets it; every property belongs to the current header at its
  position — so properties of more general kinds that follow a header stay under it
  (all powered devices show the generic component properties under "Power Component").
  Output: first all properties with no header (in order), then, for each distinct header
  in first-seen order, a header row and its properties (in order). Two headers with the
  same text count as the same header.
- Vanilla headers: `sp.powered.propertyheader` ("Power Component", on `MinVoltage`) and
  `sp.turret.AutoOperate.propertyheader` ("Auto Operate", on `AutoOperate`).

### 1.4 Value types → field kinds

| Value type | Field (§3.2) |
|---|---|
| bool | tick box |
| enum (not flags) | drop-down |
| flags enum (`MotionSensor` `Target`) | multi-select drop-down |
| int | int number input |
| float | float number input |
| point | 2 int inputs |
| 2-vector | 2 float inputs |
| 3-vector / 4-vector | 3 / 4 float inputs |
| colour | colour field (4 int inputs + preview box) |
| rectangle | 4 int inputs |
| string list (`ButtonTerminal` `Signals`) | one text box per entry |
| string or identifier (a missing string counts as `""`) | text box |
| anything else | no field |

---

## 2. Labels and tooltips (text keys)

Let **K** be the text-key owner of the property (the kind that declares it, Appendix A:
`Item`, `Structure`, `MapEntity`, `Turret`, `Powered`, `ItemComponent`, …) and **P** the
property name. Text lookups are case-insensitive; "first existing" means the first key
that has a text in the current language (with the usual English fallback, `texts.md`).

- **Label**: first existing of `K.P`, `sp.K.P.name`; else, if the mark has a fallback text
  tag, that text (even if missing → empty); else first existing of `P`, `sp.P.name`; if
  still empty, P with a space inserted before every upper-case letter except the first
  (`SpriteDepth` → "Sprite Depth").
- **Tooltip**: `sp.K.P.description`; if the edit object's own kind D differs from K and
  `D.P.description` or `sp.D.P.description` exists, that one wins (lets a derived kind
  override); if still empty: first existing of `K.P.description`, `K.P.tooltip`,
  `P.description`, `sp.P.description`; if still empty: the description of the
  serialisation declaration (English literal from the code; Appendix A omits them — the
  implementer copies none of them and shows no tooltip instead, see Abyssal notes).
- Examples (English install): `Item.SpriteColor` → `sp.item.spritecolor.name` "Sprite
  Color"; `SpriteDepth` on an item (owner `MapEntity`) → `sp.spritedepth.name` "Sprite
  Depth" (the existing `sp.item.spritedepth.name` is never used); `Structure.CastShadow`
  → no key matches (the install has `sp.structure.castshadows.*`) → "Cast Shadow";
  `LightComponent.LightColor` → no `.name` key → fallback tag `connection.setcolor` →
  "set_color" (derived; **UNVERIFIED** 2).
- Component labels of vector/point fields: X, Y, Z, W (literal) or the mark's label keys
  (vanilla: `editable.minvalue` "Min", `editable.maxvalue` "Max"). Colour fields: R, G, B,
  A. Rectangle fields: X, Y, W, H. String lists: 1, 2, 3, … All literal.

---

## 3. The property list

### 3.1 Container

- A frame filling its parent's width (style none), holding a vertical layout group
  (absolute spacing trunc(5·s)). The frame's height is recomputed to the content height
  (Σ child heights + (n − 1) × spacing) after building and after custom rows are added.
- **E**: the larger of the `Size` heights of the styles `GUITickBox` and `GUITextBox`
  (US §1.4; 30 px at 1920×1080; `GUINumberInput` has no `Size`). The caller's nominal
  24 × s row height is ignored for fields (derived quirk) but used for header rows
  (below). **UNVERIFIED** 3.
- **Title row** (optional): a text block (full width × E, fixed size) with the object's
  name (items: the item name; structures: the prefab name; components: the component
  name as spelled in the prefab XML), white text on a black background; font given by the
  caller (large for entities, sub-heading for components, normal otherwise).
- **Header row**: a text block (full width × max(trunc(24·s), 26)), header text,
  colour `TextColorBright`, sub-heading font.
- **Dim-out** (on by default; off in the sub-editor panels of §4, on in the circuit box
  panel): every label/value text of a field is drawn at alpha 0.5 while the property's
  value equals its serialisation default (a missing string equals `""`), else 1.0;
  re-evaluated after each commit of that field.

### 3.2 Fields

Layout per field (relative sizes are of the field row; "label" is a text block with the
label (§2), small font, tooltip = tooltip; "input" is a number input with the small font,
`campaign-setup.md` §5.4):

| Kind | Row | Layout | Commit |
|---|---|---|---|
| tick box | full width × E | one tick box with the label as its text, small font | on toggle; afterwards read the property back: if it differs (the setter refused), set the box to it and flash it red |
| bool, read-only | full width × max(E, 26) | label 0.5 left; value text ("True"/"False") 0.5 right | — |
| int | full width × max(E, 26) | label 0.5 left; int input 0.5 anchored top-right; range from the mark | every value change |
| int, read-only | same | value text instead of the input | — |
| float | full width × max(E, 26) | label 0.5; float input 0.5 right; range, decimals, step from the mark; ± buttons when forced, else the input's automatic rule (shown only for ints, or floats with **both** a finite min and max) | every value change (typing commits unclamped values, clamping happens on Enter/defocus, `campaign-setup.md` §5.4) |
| enum | full width × E | label 0.5; drop-down 0.5 right with one entry per enum value (its name, literal), in declaration order | on selection |
| flags enum | full width × E | label 0.5; multi-select drop-down 0.5 right with one entry per single-bit value (names; combined values such as `Any` are not listed); entries whose bit is set start selected; "at least one" is enforced unless a zero value exists | after each selection change: the selected names joined with ", " are parsed as the new value |
| text | full width × E | horizontal stretching layout, child anchor centre-left: label 0.5; text box 0.5 (0.4 when a "..." button follows), overflow-clipped, small font, max length from the mark | on Enter or when the box loses focus (§3.3) |
| point | full width × max(E, 26) | label 0.5; right 0.5: horizontal stretching layout (child anchor centre-right, relative spacing 0.05) of 2 cells 0.45 wide, each = component label 0.3 (centred) + int input 0.7; left-to-right X, Y | every value change of either input (the other component is read from the property) |
| 2-vector | same as point | float inputs with the mark's range/decimals/step/± rule | same |
| 3-vector | full width × max(E, 26) | label 0.2; right 0.8: cells 0.33, spacing 0.03 | same |
| 4-vector | same | label 0.2; right 0.8: cells 0.22 (min 50 × 0, max 150 × 50 px), spacing 0.01 | same |
| colour | full width × max(E, 26) | label 0.2 (min 80 × 26 px; text cut with "…" to its width; tooltip "label\ntooltip"); a black preview frame 0.04 wide placed right after the label, holding a button 0.8 × 0.9 (centred, no style) drawn in the current colour; right: a horizontal stretching layout (relative spacing 0.001, child anchor centre-right) of width max((row − label − preview)/row, 0.5) with 4 cells 0.18 wide, each a horizontal stretching layout: component label 0.2 (min width 15) + int input 0.7 range 0…255; left-to-right R, G, B, A | every input change updates that channel and the preview; clicking the preview opens the colour picker (§3.7) — only in the sub editor and only if no colour picker is already open |
| rectangle | full width × max(E, 26) | label 0.25 (cut with "…", tooltip "label\ntooltip"); right 0.8: cells 0.22 (min 50 × 0, max 150 × 50), spacing 0.01, int inputs range 0…9999; X, Y, W, H | every value change |
| string list | full width × (n + 1)·E | label row 1/(n+1); below, a vertical layout (relative spacing 0.01) of n rows, each a horizontal layout: index label "i+1" (0.3, max width 25 px, centred) + text box 0.7 | on Enter/defocus: text containing `;` is refused (text restored, red flash 1 s); else the entry is replaced and the property set (green flash 1 s) |

Rows whose children have a larger min height grow to it. The value shown when the field is
built is the current value; numeric inputs display with the mark's decimals.

**Text fields, extras:**

- With a translation text tag prefix T (Appendix A `tt=`): a "..." button (0.1 wide, style
  `GUIButtonSmall`) opens the text picker for T (§3.6). On every text change the box text
  is coloured style `Green` with tooltip `StringPropertyTranslate` ([translation] = the
  text of the typed key) if the typed text is an existing text key, else grey with
  tooltip `StringPropertyCannotTranslate` ([tag] = the typed text).
- The item **Tags** property: see §4.5.

### 3.3 Committing a value

1. Nothing happens while edits are locked (§3.5 updates fields with edits locked), when
   the edit object was removed, or in read-only mode (§3.8).
2. In the sub editor, if the new value differs from the current one: apply it to the other
   selected objects too (§3.4) and record an undo entry (§3.5).
3. Set the value through the property's setter (setter rules apply: clamps, wraps,
   refusals — `02-entity-editing.md` §6 for `Scale`/`Rotation`; `map-entity-prefabs.md`
   and the component specs for the rest). Errors are console errors ("Failed to set the
   value of the property …").
4. Float and vector inputs: after Enter and after each ± press/click, read the value back
   and, if it differs from the input by more than 1e‑4, show the read-back value (e.g. a
   wrapped rotation).
5. Text fields: after a successful set the box shows the value read back (item tags:
   §4.5) and flashes style `Green` for 1 s.
6. Text fields and multi-selection: while the user types, every entity selected at that
   moment is remembered; on commit, if more than one entity was remembered they are added
   back to the selection for the duration of the commit (so deselecting with unapplied text
   still edits all of them), then the previous selection is restored exactly.

Refresh: a list can re-read all of its fields from the objects; a field being edited (its
text box focused, its drop-down open) is skipped. Flags drop-downs never refresh
(derived). §4.1 says when refreshes happen.

### 3.4 Multi-selection editing

Applies only in the sub editor, with more than one entity selected, and when the edit
object is an item, structure, hull or item component. For every other selected entity:

- Edit object is an item, structure or hull: if the other entity is of the **same kind**,
  set the same property on it; otherwise, if it has a property with the same name that
  carries any editability mark, set that. (So `HiddenInGame` or `SpriteColor` typed on an
  item also changes selected structures.)
- Edit object is a component of item A: for every other selected **item** B ≠ A, take the
  index of the component among A's components of exactly the same kind, and the
  component at that index among B's components of that kind (if any); set the property
  there. A text value for an enum property is parsed as the enum name. A value of the
  wrong type is refused with the console error "Failed to set the value of the property
  "P" to V" (happens for the identifier property `FriendlyTag` of turrets, derived
  quirk).
- These writes bypass the text conversions of §3.3 step 3 (the value object is used as is)
  and do not run the read-back of step 4.
- Not touched: entities whose property is unmarked, non-item entities for component
  edits, objects that are not entities (custom interface elements).

### 3.5 Undo entries

Only in the sub editor and only when §3.3 step 2 found a change. Command contents and
merging: `02-entity-editing.md` §11.3 ("Property") and §11.5. What this part supplies:

- **Receivers**: the edit object, then every object changed by §3.4.
- **Property name** as declared (e.g. `SpriteColor`), the new value, and the old values
  grouped by value (each receiver's own previous value; a missing string counts as `""`).
- Undo/redo writes each receiver's value through its setter and, if the property panel
  shows that receiver (or the receiver's item), updates the field with edits locked and
  flashes it style `Green` (colour fields update their preview).
- **No entry** is recorded for: string-list fields (the list is changed in place, so the
  "old" and "new" values are the same object — derived quirk), required-items rows
  (§4.4), the container tag picker (§4.6), the outpost-door tick box (§4.3), Reset to
  prefab and Mirror buttons (§4.3), link changes (§6), turret handles record their own
  (§5).
- Colour picker: one entry on OK (§3.7). Transform widget releases refresh the panel
  without entries (`02-entity-editing.md` §5.3).

### 3.6 Text picker

Opened by a "..." button of a text field with prefix T.

- Message box (default type, no header/text), one button `Ok` (closes), relative size
  0.2 × 0.5, min size 300 × 400 px.
- A list box (1.0 × 0.8 of the content, anchored top-centre) that plays the select sound.
  Entries: every text key of the current language that starts with T (case-insensitive),
  sorted by the **text** (ordinal), each a text block 1.0 × 0.05 (min height 20 px)
  showing the text cut with "…" to the list width (normal font); the entry's value is the
  key. Then the edit object's extra entries, if any, in style `Green` with the entry as
  its value: item labels add their special text tags (`misc-item-components.md` §6.3).
- Choosing an entry sets the property to the entry's value (§3.3 rules incl. undo), puts
  the value into the text box and defocuses it. The picker stays open.
- Vanilla prefixes: `ItemMsg` (component `Msg`, holdable `MsgWhenDropped`), `Label.`
  (item label `Text`, custom interface labels), `terminalwelcomemsg.` (terminal welcome
  message), `RoomName.` (hull, part 04).

### 3.7 Colour picker

Opened from a colour field's preview (sub editor only; ignored while another colour
picker is open).

- **Targets**: the field's object, plus — when several entities are selected — for an item
  component, every component of exactly the same kind in every other selected item (all
  of them, not index-matched as in §3.4); for an entity, every other selected entity of the
  same kind, or of another kind that has a property of that name (any, even unmarked).
  Each target remembers its original colour.
- **Box**: message box of type `Vote` (GL §10.10: top-right placement), no header, no
  buttons, relative size (0.4 × j) × 0.3 where j = 1 − (1.4 − width/height) if the screen
  aspect width/height < 1.4, else 1 (not yet in `ui-style.md`), draggable.
- **Content** (vertical layout): title text (the property name as declared, literal;
  sub-heading font, centred top, auto-scaled vertically) 1.0 × 0.1; colour row 1.0 × 0.7
  (horizontal); button row 1.0 × 0.2 (horizontal, child anchor bottom-left, relative
  spacing 0.1, stretch) with `OK` and `Cancel` buttons 0.5 each, text centred.
- **Colour row**: a picker square (side = row height) then, filling the rest, a column
  (child anchor top-right) of: three slider rows (0.95 wide; 0.25, 0.2, 0.2 high;
  horizontal, child anchor centre-left, stretch), each = a letter label "H:", "S:", "V:"
  (0.1 × 0.2, sub-heading font, no padding, tooltips "Hue", "Saturation", "Value" —
  literal) + a slider (0.7, style `GUISlider`, bar size 0.05) + a float input (0.2, min
  width trunc(100·s), range 0…1, 2 decimals); then an info row (0.95 × 0.3, horizontal,
  stretch, relative spacing 0.1): a swatch square (height-based) showing the **new**
  colour in its upper half and the **original** colour in its lower half with a black
  1-px outline, and a hex text box (0.3 wide, no pen icon, overflow-clipped) showing
  `#RRGGBB` (upper-case hex) of the original colour.
- **Picker square** (our description of the component): the left 7/8 of its width is the
  saturation (x, left 0 → right 1) × value (y, top 1 → bottom 0) plane for the current
  hue; the right 1/8 (integer division) is a hue strip, hue 0° at the top to 360° at the
  bottom (full saturation and value). Markers: a horizontal line across the strip at
  hue/360 of its height, and a vertical and a horizontal line through the current
  (s, v) in the plane — each drawn 3 px white at 0.8 then 1 px black at 0.8. Pressing the
  primary button inside the strip or the plane grabs that area; while held and the mouse
  moves (or on the press), the grabbed area sets hue = clamp(y / h × 360, 0, 360) (and
  re-renders the plane) or s = clamp(x / w, 0, 1), v = clamp(1 − y / h, 0, 1).
- **Start values**: hue/saturation/value from the original colour (RGB → HSV:
  v = max channel; s = (max − min)/max, or 0 with hue −1 for black; hue from the
  dominant channel in 60° sectors, + 360 if negative; a grey gives an undefined hue that
  becomes 0; black's −1 is kept, derived quirk).
- **Synchronisation**: a change from any of the four sources (sliders, inputs, picker
  square, hex box on Enter or defocus) updates the other three (hue sliders/inputs hold
  hue/360; the hex text is parsed as a colour (`xml-reading.md` §4.5, errors silent) and
  converted to HSV), then **every target** gets HSV → RGB (`signal-components.md` §17
  conversion) with its own original alpha — live, while the box is open.
- **OK**: closes; applies the final colour once more; in the sub editor records **one**
  undo entry (receivers = not-removed targets, old values grouped by original colour,
  new = the final colour); if the property panel shows the field's object (or its item),
  updates that field without flashing.
- **Cancel**: closes and restores every not-removed target's original colour. No entry.
- Right-click/Escape do not close it (message box rules).

### 3.8 Read-only lists

A list can be switched to read-only: number inputs and text boxes become read-only,
other fields disabled, and commits are refused. Used by the circuit box component panel
when the box is locked (§10).

---

## 4. Entity property panels

### 4.1 Which entity, lifetime, refresh

- **Filtered selection**: the selection (`02-entity-editing.md` §1.5 order) without gaps
  that belong to a door. Rebuilt every frame by the editor's entity update (default mode
  only). The **panel entity** is its first entry; only that entity runs its per-frame
  editor update (link gesture §6, turret handles §5, discharger preview, panel creation).
- The panel is built when the panel entity runs its editor update and no panel exists for
  it; it is discarded (its focused text boxes are defocused first, which commits them)
  when the filtered selection is empty or its first entry is another entity. Also
  discarded when entities change layer through the context menu (part 01) and when
  a part rebuilds it explicitly (Reset to prefab, turret handle release).
- Wiring mode: the entity update does not run, so the panel appears only through an item
  whose HUD is updated: a selected **wire** (single selection) or an item whose connection
  panel is open (§7.3).
- GUI update list: the panel of the first filtered entity is added first every frame
  (the screen's own panels follow, part 01); an opened item adds its panel through its
  own entry (§7.3). Drawn with the GUI (GL §5).
- **Refresh** (items only): every 1 s **while the item's HUD update runs** (opened item,
  §7) and no text box inside the panel is focused, all lists of the panel re-read their
  values. A merely selected item is not refreshed (derived).
- Mouse over the panel counts as "mouse on editor GUI" for the screen (part 01).

### 4.2 Frame and placement

- Frame: default frame style, relative size 0.3 × 0.25 of the screen, min width 400 px
  (unscaled), anchored centre-right; inside, a list box 0.95 × 0.8 (centred, no style,
  does not take keyboard focus) whose content holds the lists. Item panels: list spacing
  trunc(25·s); structure panels: the list box default spacing.
- **Fit** (after building): content height = Σ (child height + list spacing); every child
  gets min = max height = its current height; frame height = clamp(content + 40, 50, maxH)
  with maxH = screen height − entity menu height − 2 × top panel bottom − 20 (sub
  editor); list box height = frame height − 40 (width unchanged). Then anchor top-right,
  offset (0, top panel bottom).
- **Items** then run the item HUD layout (MI §2.4) with the panel in the move list,
  disallowed areas = the entity menu, the top panel and the entity-menu toggle button,
  clamp area = the item HUD area; structures stay where placed.
- 1920×1080, s = 1: frame width 576 px; list width 547 px.

### 4.3 Item panel

Content of the list box, in order:

1. **Item list** (title = item name, large font; list background black × 0.7 — the
   layout group draws its colour, GL §4.5). Fields per §1.3 for the item kind. Custom
   rows inserted into it (child index 0 = title; each insertion clamps the index to the
   last position; later insertions push earlier ones down), in this order of insertion:
   - if the prefab is `linkable`: at 1 a text `HoldToLink` and at 2 a text `AllowedLinks`
     + ": " + the prefab's allowed links joined with ", " (or `None`), both small font,
     style `Orange`, content width × trunc(20·s), fixed (label punctuation per language:
     MI §1);
   - if the item has a container component: at 3 the **container tag row** (§4.5);
   - at the end: the **button row** (below);
   - if the main sub is an outpost module: at 1 a tick box (content width × 10 px, small
     font) `sp.structure.removeiflinkedoutpostdoorinuse.name`, tooltip
     `sp.structure.removeiflinkedoutpostdoorinuse.description`, state =
     `RemoveIfLinkedOutpostDoorInUse`; toggling sets it directly (no undo, no
     multi-edit);
   - if the item has a layer: at 1 a text `editor.layer` + ": " + layer name (content
     width × trunc(20·s), min height the same).
   Example (linkable container in a layered outpost module): title, layer, outpost tick
   box, link hint, allowed links, container tag row, fields…, buttons. Without linking,
   the container tag row lands after the second field (index 3).
2. **Button row**: horizontal stretching layout, content width × trunc(20·s) (then min
   height = its tallest child, fixed), relative spacing 0.02; buttons 0.23 wide, style
   `GUIButtonSmall`, labels auto-scaled to one common scale:
   - `MirrorEntityX` (tooltip `MirrorEntityXToolTip`; enabled iff the prefab can flip
     horizontally), `MirrorEntityY` (tooltip `MirrorEntityYToolTip`; enabled iff it can
     flip vertically): behaviour and colouring `02-entity-editing.md` §7.3;
   - `ReloadSprite` (only if the item has a sprite): re-read the sprite definition from
     the prefab XML and reload its texture; turrets also their barrel, rail, charge and
     spinning-barrel sprites (no tooltip);
   - `ResetToPrefab`: every selected item and structure (and the panel entity if not
     selected) is reset (§4.7); then the panel is rebuilt. No undo.
3. For each item component in the item's component list order
   (`submarine-format.md` §3.3.2), **skipped** if it has no required items, no
   placeholder required items and no property with any editability mark (marks counted
   regardless of conditions, so a component may show only its title):
   - a horizontal line: frame 1.0 × 0.02 (relative to the list content), style
     `HorizontalLine`;
   - the **component list** (title = component name, sub-heading font; background black
     × 0.7);
   - **required-items rows**: the component's required items of every kind; if it has none,
     its placeholder entries (empty requirements the prefab declares, kept only in the
     editor). Each row is inserted at index 1 (so they appear in reverse order): a text
     block (content width × trunc(20·s), fixed, padding 10/0/10/0, small font) with text
     `<kind>.required` (fallback "<kind> required" literal; kind = `Equipped`, `Picked`, …)
     and tooltip `<kind>.required.tooltip` if it exists; inside it, anchored centre-right,
     a text box 0.5 × 1 (small font, overflow-clipped) with the identifiers/tags joined by
     ","; the row height becomes the text box's min height. On Enter or defocus the text is
     parsed as the identifier list and the box shows the normalised list. No undo; saved
     as the component's `requireditem` children (part 06);
   - component additions (§4.4);
   - the list's height is recomputed.
4. Then the frame is fitted (§4.2).

### 4.4 Component additions

- **Custom interface** (`CustomInterface`): for every interface element i (1-based) two
  text fields appended to the component list: label "Label #i" and "Signal #i" (literal,
  not translated, no tooltip) editing that element's label (with the `Label.` text
  picker) and signal. The edit object is the element: no multi-edit; undo entries are
  recorded with the element as receiver.
- **Controller**: debug builds only (limb position fields) — not reproduced.
- Turret rotation limits: §5.1. Electrical discharger: while Space is held on the panel
  entity the node search preview runs (`misc-item-components.md` §ElectricalDischarger,
  "Editor").

### 4.5 Item tags field and container tag row

- The item's `Tags` field is a two-row text field (height 2E):
  - row 1 (0.5 of the height): label, a text box with the **instance tags without the
    prefab's tags** (comma-separated entries equal to a prefab tag removed; entries are not
    trimmed), and a "..." button (0.1 wide, default button style) that opens the container
    tag picker (§4.6) for this box;
  - row 2: label `predefinedtags.name` (tooltip `predefinedtags.description`) and a
    read-only text box (no pen icon, small font, overflow-clipped, same tooltip) with the
    prefab tags joined by ",".
  - Commit: the typed text is applied; the setter makes the instance tag set = prefab
    tags ∪ typed tags; the box then shows the set without prefab tags again.
- **Container tag row** (items with a container): a horizontal layout (panel width ×
  trunc(20·s), fixed): a cell 0.25 wide (child anchor centre-right) with a button 0.95 ×
  1 `containertaguibutton` (style `GUIButtonSmall`, auto-scaled label) that opens the
  container tag picker (§4.6) bound to the tags box; and a text 0.8 wide
  `containertaguibuttondescription` (small font, style `Orange`), cut with "…" to
  (item list width − button cell width), with the full text as tooltip when cut.

### 4.6 Container tag picker

- Message box (default type, no header/text), one button `Ok` (closes), relative size
  0.45 × 0.6, min 500 × 400 px.
- Info icon: image 0.066 × 0.066 of the inner frame, relative offset 0.015, style
  `GUIButtonInfo`, tooltip `containertagui.tutorial`, ignores layouts.
- A layout 1.0 × 0.85 of the content holding a list box 1.0 × 1.0:
  - **Header row** (1.0 × 0.075, horizontal): non-focusable buttons (style
    `GUIButtonSmallFreeScale`, upper case) `tagheader.tag` 0.4, `tagheader.items` 0.5,
    `tagheader.count` 0.1.
  - Container tag prefabs (`Content/ContainerTags.xml`; IH §4.5) are grouped by
    `category`; categories ordered by their identifier (ordinal), tags inside a category by
    identifier. Per category: a **category button** 1.0 × 0.075 (style
    `GUIButtonSmallFreeScale`, colour × 0.66) containing a horizontal stretching layout: text
    `tagcategory.<category>` (sub-heading font), an arrow image (1.0 × 0.5, height-based,
    style `GUIButtonVerticalArrowFreeScale`) and a 0.025 spacer. Then one **tag row** per
    tag (1.0 × 0.1, horizontal, child anchor centre-left), **visible only if the tag is
    recommended for the main sub's type** (category → sub type: `Submarine` → player,
    `AbandonedOutpost` and `Ruin` → outpost module, `Enemy` → AI-controlled, any other
    category → the sub type of the same name; no sub info → player):
    - 0.4: a centred tick box with the tag's name (`tagname.*` with the optional
      `<suffix>.tagnamesuffix`, IH §4.5; small font, cut with "…"), tooltip = the tag
      description; ticked iff the item's instance tag set contains the tag (prefab tags
      are part of that set);
    - 0.5: an icon strip (0.8, clipped) and a "..." button (0.8 of a 0.2 cell, style
      `GUICharacterInfoButton`, tooltip `containertagui.viewprobabilities`) that opens the
      item popup;
    - 0.1: a count text (centred): "n (r)" where n = number of items in the main sub and
      subs connected to it that have the tag (instance or prefab), r = the tag's
      `recommendedamount`; tooltip `ContainerTagUI.RecommendedAmount` if `warnifless`
      (default true) else `ContainerTagUI.SuggestedAmount`. If the row is recommended for
      this sub, `warnifless` and r > 0: n < r → style `Red`, "*" appended, tooltip +
      blank line + `ContainerTagUI.RecommendedAmountWarning` in `gui.red`; else style
      `Green`.
    - The arrow points down (flipped) when the category has no hidden rows. Clicking the
      category button flips the arrow and toggles the visibility of the category's rows.
  - Ticking adds the tag to the item, unticking removes it (directly, no undo, no
    multi-edit); then the tags box (if any) shows the instance tags without prefab tags,
    and the count text is recomputed.
- **Items of a tag**: every item prefab (prefab order) with a preferred-container entry
  whose primary or secondary list contains the tag (`initial-supplies.md` §6); for each:
  p_all = max of the entries' `spawnprobability`; p_campaign: for each entry in order,
  if not `notcampaign` → max(p_campaign, p_all so far); if not `notcampaign` or
  `campaignonly` → max(p_campaign, the entry's probability). Prefabs hidden in menus with
  p_all ≈ 0 are not shown.
- **Icon strip**: square cells (side = strip height) 8 px apart, each the small slot
  sprite scaled to the cell and the prefab's inventory icon (or sprite) fitted × 0.9 in
  its inventory icon colour; hovering a cell shows the prefab tooltip. If the cells are
  wider than the strip, the strip scrolls left at one cell per second while hovered (it
  finishes the current cell after the mouse leaves) and wraps around; cursor stays the
  default arrow.
- **Item popup** ("..."): replaces an open popup; a frame (square, side = the picker
  layout height) at the button centre, moved up/left to stay on screen, ignoring layouts;
  inside a padded layout (0.9): tag name (1.0 × 0.1, centred, sub-heading font), a list
  1.0 × 0.7 with a header row (`tagheader.item` 0.66, `tagheader.probability` 0.33; same
  header button style) and one row per item sorted by p_all descending (1.0 × 0.1): icon
  (height-based, inventory icon colour) + name (cut) in 0.66 with the prefab tooltip, and
  the probability 0.33 right-aligned as `percentageformat` ([value] = p × 100 rounded to 1
  decimal, invariant), style `Red` when 0; a tick box `containertagui.campaignonly`
  (tooltip `containertagui.campaignonlytooltip`, initially ticked) switching the shown
  probability between p_campaign (ticked) and p_all, recolouring (0 → `Red`, else
  `TextColorNormal`); a `Close` button removing the popup.

### 4.7 Structure panel and reset

- Structure panel: same frame and list box (default spacing); the structure list (title =
  name, large font, black × 0.7 background); inserted rows: outpost-module tick box at 1,
  layer text at 1 (as for items); button row (relative spacing 0.01; height = the tallest
  button's min height): `MirrorEntityX`, `MirrorEntityY` (always enabled), `ReloadSprite`,
  `ResetToPrefab`; then fit (§4.2). No item HUD layout. No refresh timer.
- Changing the structure's `Scale` field also multiplies its texture offset by (new scale /
  scale when the offset was last set) (`02-entity-editing.md` §6).
- **Reset to prefab**: every serialisable property is set to its serialisation default and
  then to the prefab element's attribute value where present (editable or not); then:
  - item: sprite definition re-read, rect size = sprite size × prefab scale (position
    kept), sprite depth = sprite depth, condition = max condition, every component reset
    the same way from its prefab element (pickables become pickable again, messages
    re-parsed, required items re-read from the prefab), re-attached if it was attached;
  - structure: max health = prefab health, sprite re-read, sprite depth = sprite depth,
    "no AI target" from the prefab.

### 4.8 In-game variant (hook for `machine-interfaces.md` §17)

The same builder serves the in-game property editor of items with in-game editable
properties (selected, or "editable when equipped"):
- property sets per §1.1 "in game" column; components included only if they allow in-game
  editing (`AllowInGameEditing`) and have an IG property or a currently true "anywhere"
  conditional; component lists without titles; no link texts, container row, buttons,
  outpost tick box, layer text or required-items rows; component additions (§4.4) still
  run;
- fit: maxH = inventory lower area top − crew area bottom − 10; anchored top-right at
  y = health-bar affliction area top − height − trunc(10·s) (`character-hud.md` areas);
- refreshed every 1 s unless a text box of the panel is focused; the 1 s timer restarts
  whenever the item writes a property-change network event; every commit also creates the
  item's property-change network event (networking hook).

---

## 5. Component overlays tied to properties

### 5.1 Turret rotation limits

Drawn in the editor world pass for every **selected** turret item (not while the HUD is
hidden), at the barrel pivot P (screen-space conversion as world drawing):

- a light-green line from P along the middle angle (min + max)/2, 60 units long;
- the arc: radius R = 300 / zoom × s (screen units), line thickness 1/zoom, style
  `Green`: |max − min| < 0.02 → a line from P at the middle angle; range ≥ 2π → a full
  circle (180 segments); else a sector from min to max with trunc(|90 × range|) segments.
- two square handles ("min", "max"): size max(trunc(16·s), trunc(16·s)/zoom), line width
  max(1, 1/zoom), yellow, input area inflated by 20 px, tooltips "Min: n" / "Max: n"
  (literal; n = the limit in whole degrees, truncated), placed at P + (cos, sin)(limit) ×
  R. They respond without the mouse having to be on them once grabbed.
- Grabbing (primary press in the input area): colour style `Green`; remember the old limits.
  While held (also outside the input area): angle a = direction angle of (mouse world
  position − P) in (−π, π], then replaced by its coterminal value (a ± 2π) if that is closer
  to the previous angle (the limit's value when grabbed, then the last computed angle),
  clamped to [−2π, 2π]. If |a − current limit| > 0.8 × 2π, the **other** limit is shifted
  by −2π when a < current limit, else by +2π (wrap). Min := clamp(a, max − 2π, max);
  max := clamp(a, min, min + 2π). Barrel rotation := (min + max)/2. Selection changes are
  suppressed for the frame.
- Release: colour yellow; the panel is rebuilt; the limits are written through the
  `RotationLimits` setter (`turrets.md` §3.4); in the sub editor one undo entry
  (receiver = the turret component, property `RotationLimits`, new and old values in
  degrees).
- The handles are updated by the panel entity's editor update, and the "max" handle also
  while being drawn (so it reacts twice per frame and also on non-first selected turrets;
  derived quirk).

### 5.2 Others

The transform widget (scale/rotation, light range, label text scale, turret limits
scaling) is part 02 §5. Electrical discharger preview: §4.4.

---

## 6. Linking

### 6.1 Gesture

Each frame, in the panel entity's editor update (default mode; not while the transform
widget is grabbed), if the panel entity is **linkable** and Space is **held** and the
primary or secondary button was **clicked** (press → release edge): take the first entity
of the highlight set (`02-entity-editing.md` §1.6) other than the panel entity whose hit
test contains the mouse world position. If found:

- already in the panel entity's link list → remove it there, and remove the panel entity
  from the target's list;
- else → append it to the panel entity's list, and append the panel entity to the
  target's list **only if the target is linkable**.

Linkable: items and structures whose prefab has `linkable="true"` (154 vanilla prefabs);
hulls and linked subs always (their rules: part 04). The selection does not change (the
selection update ignores clicks while Space is held). Links are not checked against
`allowedlinks` when made. No undo entry, no sound.

### 6.2 Allowed links

A link from prefab A to target prefab B is **allowed** if any holds: B is a structure and
A's `allowedlinks` contains `structure`; B is an item and A's list contains `item`; A's
list contains B's identifier; B's list contains A's identifier; one of B's tags is in A's
list; one of A's tags is in B's list. Hull and gap prefabs have the identifiers `hull`
and `gap`. Vanilla lists: `structure,item` (8 prefabs), `railgun` (6), `gap,hull,structure,item`
(5), `vent`, `statusmonitor` (4 each), `door` (3), … Allowed links drive game behaviour
(side-by-side HUDs, MI §2; turret control, `turrets.md`; vents, …), not the editor.

### 6.3 Drawing

When the links overlay is on (top-bar toggle `ShowLinks`, part 01; default on) and the
HUD is not hidden, every item and structure drawn in editing mode draws one line per link
from its world position to the target's world position: colour red (style `Red`) × 0.5 if
not allowed; light green × 0.5 if allowed; purple × 0.5 if allowed and either end is an
item with `DisplaySideBySideWhenLinked`. Each link is drawn twice: width 3 at colour ×
0.25, then width 1 at the colour. Both directions of a symmetric link are drawn (the same
line twice).

### 6.4 Saved form

Links are written as the entity's `linked` attribute: the ids of linked entities that are
saved, have the same removed state and (when the linked entity has a sub) the same
outpost-ness as the writer; written whenever the link list is non-empty (possibly empty
text). Reading: `submarine-format.md` §3.1, §6.1. A one-directional link (target not
linkable) is stored only on the linking entity.

---

## 7. Opening items in the editor

### 7.1 Triggers

- **Use key** (`key-bindings.md` `Use`), default mode, no text focus, dummy present:
  - nothing opened: the first highlighted item that has a component with an interface
    frame other than connection panel and repair, and (no container component, or any
    container that draws its inventory, or a circuit box) → open it;
  - something opened → close (§7.4).
- **Context menu `label.openlabel`** (`02-entity-editing.md` §10.5 condition) → open.
- **Escape** (dummy present) → close.
- **Click outside** (not wiring mode, nothing placing, no dragged prefab): a primary
  **press** or secondary **click** with the mouse on no GUI element and not on an
  inventory closes it. The original also requires the press to be outside the item's
  rectangle, but compares screen coordinates with internal world coordinates, so in
  practice every such press closes (derived; **UNVERIFIED** 4).
- If the opened item is no longer the selected entity and not in wiring mode, it is
  closed at the next update.

### 7.2 Opening

1. Item has a planter component → open the planter editor (§7.6); stop.
2. No dummy → stop.
3. Item is (a loose holdable, i.e. not attached, or wearable) and has a container
   component — it is **carried open**: remember the item's position; move the dummy (all
   limbs and collider) there; mark the container "keep open when equipped" (permanently
   for that component instance, derived); try to put the item into the dummy's inventory
   in any of its allowed slots except the generic `Any` slot; on failure stop (nothing
   opens).
4. Clear the selection, select the item (with companions), make it the dummy's selected
   item, re-apply the entity-menu filter (part 01), stop any selection drag.

### 7.3 While opened

- Each frame (dummy alive): outside wiring mode all of the dummy's inventory slots are
  placed at the top centre of the entity menu (x = menu centre − slot width/2, y = menu
  top), so sub-inventories of carried items open there; the character inventory itself is
  not drawn outside wiring mode (sub-inventories are shown by the editor branch of the
  inventory update, hovering uses the sub-inventory frame); a carried-open item keeps the
  dummy teleported to the remembered position; items in the dummy's inventory follow the
  dummy.
- The opened item's HUD update runs with the dummy as user (MI §2, INT §14.2): interfaces
  of its components (and of linked items shown side by side) are active and usable;
  required items are checked as in game (`interaction.md` §3.8, `ignoreineditor`).
  The item's property panel is created by the same update and joins the HUD layout
  (§4.2). The interface is drawn even if the dummy could not interact with it. The
  character HUD's own drawing pass (equipped-item HUDs) runs only in wiring mode.
- The editor's selection update, placement and context menu are off while an item is
  opened (part 02).
- A carried-open **wearable** is invisible on the invisible dummy, so the editor draws its
  sprite at its draw position (scale, sprite colour, sprite depth) and a white rectangle
  outline of its rect (thickness max(2/zoom, 1)) in the world pass.
- Camera: keyboard camera movement and middle-mouse panning are disabled while a circuit
  box is opened (§10).

### 7.4 Closing

Nothing opened, no dragged prefab and nothing carried → nothing. Else: clear the dragged
prefab; the dummy deselects the item; a carried-open item is dropped by the dummy and put
back at the remembered position with rotation 0; re-apply the entity-menu filter.

### 7.5 Container contents in the editor

Placing from the entity menu (dragged prefab, Shift-placement, assemblies): 
`02-entity-editing.md` §2.5 (assembly items come from §9.6). Further editor rules for the
slots of open container windows and sub-inventories:

- **Ctrl held**: dragging of inventory items is cancelled; the slot under the mouse is
  tinted style `Red` × 0.3. A primary **click**, or holding the button and moving ≥ 20·s
  px from where the hold started, on an occupied slot: flash the slot border style `Red`
  (fade-in 0.1 s, fade-out 0.4 s), play `PickItem` (click only), add a single-item delete
  command to the bulk buffer ("remove" group, `02-entity-editing.md` §11.5), delete the
  item's own contents and remove the item. With a dragged prefab and Ctrl held, slot
  painting is suspended.
- **Double click** (quick use, INV §12.3) on an item in a container, outside wiring mode:
  flash its slot border `Red` (0.1/0.4), play `PickItem`, store a delete command and remove
  it (instead of any equip/use action).
- **Moving between slots** (normal drag and drop): each item that ends in the target slot
  stores an inventory-move command (`02-entity-editing.md` §11.3).
- **Dropping outside any slot** (not on another character or item): first store an
  inventory-place command with the "dropped" flag for the dragged items (if they had a
  parent inventory); then, if the mouse is over the entity menu → remove the items; else
  in wiring mode → remove them; else → drop them into the world at the dummy (default
  drop rules) as a dropped stack. Sound `PickItem` if removed, else `DropItem`. The drag
  tooltip reads `Delete` (style `Red`) over the entity menu, else `DropItem`.
- Character-inventory slots cannot be selected outside wiring mode; the number keys do
  not switch hotbar slots on the frame they pick a wire (§8).

### 7.6 Planter editor

A message box titled with the planter item's name, buttons `applysettingsbutton`
("Apply") and `cancel`, relative size 0.25 × 0.45, content layout 1.0 × 0.78 (child anchor
top-centre):

- **Seed list**: a horizontal list box 1.0 × 0.4 (scroll bar always visible), one square
  entry (height-based, style `ListBoxElement`, tooltip = name) per item prefab the
  planter's container can hold, showing its inventory icon (or sprite) fitted in its
  inventory icon colour (or sprite colour). Entries can be dragged out of the list
  (multi-select needs Shift; the dragged entry is drawn at the mouse).
- An arrow frame (0.15 × 0.1, height-based, style `GUIButtonVerticalArrow`, flipped
  vertically) with tooltip `subeditor.plantertools.tooltip`.
- **Slots** row (1.0 × 0.4): one cell per plant slot of the planter, laid out: 1 slot →
  centred cell 0.33 wide; 2 → a centred half-width horizontal group of 0.5 cells; 3 →
  horizontal group of 0.33 cells; more → a horizontal scrolling list of 0.33 cells. Each
  cell (style `ListBoxElement`) draws the small slot sprite (square, centred) and holds a
  one-entry list (0.9, height-based) with the seed currently planted in that slot (if the
  slot index is within the planter's seeds).
- Releasing a dragged seed over a cell puts that seed into the cell (replacing). A seed in
  a cell can be dragged out; releasing it outside the dialog or over the seed list clears
  the cell. Double-clicking a seed in a cell clears it.
- **Apply**: closes; clears the planter's container and its seed state; for each cell with
  a seed: create the seed item in the main sub, put it into the container at the slot index
  (no swap/combine, no network event; failure → console error "Failed to add the item
  "<name>" to the planter (index i)" and the item is removed); if it is growable: generate
  its stem, mark it not decayed and not fully grown, grow branches until the maximum vine
  count or until it cannot grow; if still not decayed mark it fully grown; set every vine
  tile to the "fully grown with flowers" step; restore full health; record it as the
  slot's seed (growth rules: `growables.md` §7, §18). No undo entry.
- **Cancel**: closes, no change.

---

## 8. Wire picker panel (delta on `wiring.md` §9)

- Created when wiring mode is entered (after the dummy is recreated and a screwdriver is
  put into its right hand, part 01). Frame: relative 0.03 × 0.35 of the screen, min
  120 × 300 px, anchored top-left at (trunc(10·s), top panel height + entity count panel
  height + trunc(10·s)). Inside: a list box 0.9 × 0.9 (centred, plays the select sound, does
  not take keyboard focus). Entries in the order of `wiring.md` §9: a frame (list content
  width × list width/2, style `ListBoxElement`) with an image 0.9 (centred, fitted) of the
  prefab sprite in the prefab sprite colour, hover colour = lerp(sprite colour, white,
  0.3), selected colour = lerp(…, 0.6).
- Shown (update list and drawing) only in wiring mode; drawn manually after the dummy's
  HUD.
- **Choosing an entry**: if the dummy already holds a wire of that prefab → drop and
  remove it; the choice is refused (the entry does not stay selected). Otherwise create a
  new wire item (no sub); if the dummy's left-hand slot holds an item of another prefab,
  drop and remove that item (any item); put the wire into the left-hand slot (no swap, no
  combine).
- Each frame (wiring mode, no text focus): if the dummy holds no item tagged `wire`, the
  list is deselected. Number keys `1`…`9` select entries 1…9 and `0` selects entry 10 (if
  it exists); the inventory's own number-key handling is skipped that frame.
- The circuit box view reuses the same panel builder (CB §8.6).
- The top bar's linked-sub drop-down is not a panel of this part: choosing a sub makes a
  linked-sub prefab for it the placing prefab (part 04).

---

## 9. Item assemblies

### 9.1 Content and file format

- Content type `ItemAssembly` (`content-packages.md` §2.1; not synced in multiplayer).
  A file holds one `ItemAssembly` root element, or an `ItemAssemblies` root with such
  children (generic prefab file rules incl. `<Override>`, `content-packages.md` §5.2).
- `ItemAssembly` attributes:

| Attribute | Default | Meaning |
|---|---|---|
| `identifier` | the `name` attribute | prefab identifier (vanilla: present on the 27 player-facing assemblies; the alien ones use the name, e.g. "Alien Turret Assembly") |
| `name` | "" | display-name fallback; display name = text `EntityName.<identifier>`, else this |
| `description` | "" | description = text `EntityDescription.<identifier>`, else this |
| `hideinmenus`, `hideineditors` and the other prefab attributes | as for map entity prefabs | `map-entity-prefabs.md` §1.6; category is always `ItemAssembly`; no sprite, no tags, no allowed links, no aliases |

- Children: entity elements exactly as in a `.sub` (`Item`, `Structure`, `Hull`, `Gap`,
  `WayPoint`, …; `submarine-format.md` §3), with `rect` relative to the assembly origin
  and an optional `hideinassemblypreview="true"`. Ids are file-local (remapped on every
  instancing).
- Vanilla: 49 files (`Content/Items/Assemblies/*.xml` 23, `…/Alien/*.xml` 26); 27 with
  `hideinmenus="false"`.

### 9.2 Data derived at load

- **Contained ids**: for every child with an `ItemContainer` child element, its `contained`
  attribute split by "," (slots) and each slot by ";" (items); every integer is a
  contained id.
- **Preview entities**: every child whose `ID` (> 0) is not a contained id and that has no
  `Wire` child element (case-insensitive): identifier = its `identifier` attribute or, if
  absent, its element name in lower case (`hull`, `gap`, `waypoint`…); its `rect`; its
  `rotation` in degrees → radians. Children with `hideinassemblypreview` are left out of
  the preview list but still count for the bounds.
- **Bounds** over those children: left = min x, bottom = min (y − h), right = max (x + w),
  top = max y; rectangle (left, bottom, right − left, top − bottom); none → (0, 0, 1, 1).

### 9.3 In the entity menu

- Listed under the `ItemAssembly` category; hidden ones only in debug draw mode (entry
  rules: part 01).
- **Icon**: instead of a sprite image, a custom-drawn area 1.0 × 0.75 of the entry's
  padded frame (anchored top-centre, contents clipped to the frame, tooltip = the entry's
  tooltip). Drawing (skipped while UI textures are loading): scale = min(area w / bounds w,
  area h / bounds h) × 0.9; for each preview entity whose prefab exists and is not a hull,
  gap or waypoint prefab: draw that prefab's placement preview into the rectangle
  (x × scale + area centre x, y × scale − area centre y, w × scale, h × scale) (y in the
  world-up convention of placement drawing) with scale = prefab scale × scale and the
  entity's rotation. The icon is centred on the assembly **origin**, not on its bounds
  (derived; **UNVERIFIED** 6).
- **Delete button**: only for assemblies whose package is a local package with exactly
  one file: a button 1.0 × 0.2 (min height 20 px) anchored bottom-centre of the padded
  frame, text `Delete`, style `GUIButtonSmall`. Click → message box `DeleteDialogLabel` /
  `DeleteDialogQuestion` ([file] = assembly name) with `Yes`, `Cancel` (both close). Yes:
  1. remove the prefab from the assembly collection;
  2. if its package is local with one file: delete the package folder recursively, refresh
     the local package list and drop removed packages from the enabled list; a failure
     here → console error "Deleting item assembly "<name>" failed." with the exception;
  3. reopen the entity menu on the `ItemAssembly` category (rebuilds the lists, forces
     default mode, closes the save/load dialogs, part 01); a failure of 1–3 → console
     error `DeleteFileError` ([file] = name).

### 9.4 Placing (instancing at a point)

- Placement follows `02-entity-editing.md` §2.2 (16 × 16 rect, Shift keeps the prefab).
  **Preview**: the generic preview plus every preview entity's prefab placement preview
  (hulls and gaps included) at its rect offset by P (P = the anchor if set, else the
  grid-snapped mouse world position), with prefab scale and rotation.
- **Instancing at P** (also used by paste, §9.5, and inventory placement, §9.6):
  1. id offset O = the first id of a run of free ids (scanning 1 … reserved start) at least
     as long as the number of child elements (0 if none);
  2. load the children into the main sub like a sub's entity list with the remap at offset
     O (`submarine-format.md` §3, §4.2; ids §4) — the sub's own post-load and hidden-container
     rules apply; no entities → stop;
  3. for every created entity: move by P, set its sub to the main sub; for wire items:
     if the item's position is farther than |H|/2 from the main sub's hidden position H,
     move it by P once more (derived quirk for wires saved at the hidden position), then
     move the wire's nodes by P − H;
  4. run the map-loaded steps for these entities (links, containers, wires, door gaps…;
     `submarine-format.md` §5 step 10 a–c);
  5. in the sub editor with "select": the selection := the new entities (with companions);
  6. rebuild the editor's layer list from the entities (part 01).
- Placement passes P = the placement rect's top-left minus the main sub position and
  selects; then, if anything was created, stores an **add** command without inventory
  handling (`02-entity-editing.md` §11.3, §2.6 for the active layer).

### 9.5 Paste from the clipboard and `.xml` drop

- "Paste item assembly" (Shift context menu): `02-entity-editing.md` §10.6 (uses §9.4 steps
  1–5 with the root element's children, P = mouse world position unsnapped; no layer
  rebuild).
- Dropping a `.xml` file onto the window (dispatch: part 05): read the file as text and
  paste it the same way at the world position of the OS mouse position (the editor's own
  mouse state is stale while the window is inactive).

### 9.6 Assembly items for inventories

Used by Shift + assembly and slot painting (`02-entity-editing.md` §2.5): instance the
assembly at (0, 0) in the main sub (§9.4 steps 1–4 and 6, no selection) and return the
created **items** that are not inside another inventory. Structures, hulls etc. of the
assembly stay in the world at the origin and are not part of any undo command (derived
quirk); contained items travel with their containers.

### 9.7 Saving the selection as an assembly

**Button**: a frame (style `InnerFrame`) child of the top panel, anchored bottom-left with
pivot top-left, relative 0.08 × 0.5 of the top panel, min trunc(250·s) × trunc(80·s), offset
(trunc(10·s), −(entity count panel height) − trunc(10·s)); a button 0.9 × 0.8 centred with
`SaveItemAssembly` (label auto-scaled horizontally); the frame's min height then grows to
button height / 0.8. Visible iff something is selected, not in wiring mode and no circuit
box is opened. (Placement among the other top-bar frames: part 01.)

**Dialog** (click → switch to default mode, then):

- A full-screen invisible button (no style) as root; clicking it (not its children) closes
  the dialog; a `GUIBackgroundBlocker` frame (canvas size) behind; a secondary click
  anywhere also closes it (it shares the sub save dialog's slot, part 05).
- Inner frame: relative 0.25 × 0.35, min 400 × 350 px, centred, default style; padded
  vertical layout 0.9 × 0.9 (centred, spacing trunc(5·s), stretch):
  1. `SaveItemAssemblyDialogHeader` (large font; height from text);
  2. `SaveItemAssemblyDialogName`;
  3. name text box 0.6 × 0.1;
  4. (debug builds only) tick box `SaveItemAssemblyHideInMenus` 1.0 × 0.1;
  5. description: a list box 1.0 × 0.5 holding a text box (full size, small font, style
     `GUITextBoxNoBorder`, wrapped, aligned top-left, padding trunc(10·s)) that grows with
     its wrapped text (height = max(list height, text height + 10)) and keeps the list
     scrolled to the end;
  6. button area 1.0 × 0.1 (no style, min height = the buttons' min height): `Cancel` 0.25
     anchored bottom-left (closes); `SaveSubButton` 0.25 anchored bottom-right (saves).
  (`SaveItemAssemblyDialogDescription` exists in the texts but is not used.)

**Save**:

1. Name empty or whitespace → HUD message `ItemAssemblyNameMissingWarning` (style `Red`),
   flash the box; stop.
2. Name contains a character invalid on any platform (`"`, `<`, `>`, `|`, control
   characters 0–31, `:`, `*`, `?`, `\`, `/`) → `ItemAssemblyNameIllegalCharsWarning`
   ([illegalchar] = the first such character in that list order found in the name), flash;
   stop.
3. Trim whitespace, then trailing `.` and spaces; write the result back into the box; empty
   → step 1's message.
4. Hide-in-menus = the debug tick box (false in release builds).
5. Paths: folder `LocalMods/<name>`, file `LocalMods/<name>/<name>.xml`. If the file exists
   → message box `Warning` / `ItemAssemblyFileExistsWarning` with `Yes` (save) and `No`
   (close only); else save.
6. **Save**:
   a. Package: the local regular package that lists this file; if none, create a new local
      package named `<name>` containing one file entry of type `ItemAssembly` with path
      `%ModDir%/<name>.xml` (`filelist.xml` writer and folder-name sanitising: part 06,
      `workshop-menu.md`), refresh the local package list.
   b. Build the document (below) and write it to the file (document writing: part 06); a
      write failure → console error "Failed to save the item assembly to "<path>"." with
      the exception; stop.
   c. Reload that package (`content-packages.md`); a failure is an unhandled error in the
      original (crash). If the package is not enabled: enable it (appended to the enabled
      regular packages) and write the player config (`settings.md` §8).
   d. Rebuild the entity list and reopen the entity menu on the current category.
7. The dialog closes (also when the overwrite question is pending).

**Document**:

1. Root `ItemAssembly` with `name` = name, `description` = the description text,
   `hideinmenus` = `true`/`false`. No `identifier` (so the identifier is the name).
2. Copy the selection (selection order) as a group exactly as Copy does
   (`02-entity-editing.md` §10.1–10.2) — **the editor clipboard now holds these copies**
   (derived quirk; **UNVERIFIED** 8). Take every entity created by that copy, in creation
   order (each copy is followed by the copies of its contents, recursively; a door copy
   without a linked gap copy also creates its gap). The i-th created entity gets the layer of the
   i-th selected entity (index pairing; with filled containers the layers shift onto the
   wrong copies, derived quirk; **UNVERIFIED** 7).
3. Copies that are inside an inventory, and wire items with at least one connected end,
   are "hidden": their position is set to (0, 0).
4. Bounds over the other copies in world coordinates: C = centre; minus the main sub's
   hidden position → local centre c. Offset (all copies, also hidden ones): move by
   (−round16(c.x), −round16(c.y) + 8), where round16 rounds to the nearest multiple of 16
   with ties to even. (So the origin is the selection centre snapped to the grid, half a
   cell above.)
5. Temporarily select the copies; write each copy as a child element in creation order
   with its sub = the main sub (entity element writing: part 06); hidden ones get
   `hideinassemblypreview="true"`. Restore the previous selection (with companions).

---

## 10. Circuit box in the editor (delta on `circuit-box.md`)

- Opening: Use key or context menu "Open" (§7.1; allowed even though its container draws
  no inventory). Closing as §7.4.
- While a circuit box is the opened item: camera keyboard movement and middle-mouse
  panning of the sub editor are off; the "Save as item assembly" and "Snap to grid" frames
  are hidden.
- Resource rule: none needed; the editor records `fpgacircuit` as the used resource
  (CB §5.1).
- **Component panel** (CB §8.7): component lists are built with the **editor** property set
  (§1.1) in editors, the in-game set otherwise; a component is still listed only if it
  has an IG property or a currently true conditional property; holdable components are
  skipped; in game, components not allowing in-game editing are skipped; lists have no
  titles and **dim default values** (§3.1); they are read-only while the box is locked;
  component additions (§4.4) run; if no list has a field the panel is hidden. Commits in
  the sub editor record undo entries (§3.5) for the internal components.
- Wire picker: §8 builder (CB §8.6).

---

## Keyboard and mouse

| Input | Condition | Effect |
|---|---|---|
| Typing, Enter, focus loss | a property field focused | edit/commit (§3.2–3.3) |
| ± buttons of a number input (hold repeats) | numeric field | step value (`campaign-setup.md` §5.4) |
| Primary click on a colour preview | sub editor, no colour picker open | open colour picker (§3.7) |
| Drag in the picker square | colour picker open | set hue or saturation/value |
| Space held + primary or secondary click on another highlighted entity | default mode, panel entity linkable, transform widget not grabbed | toggle link (§6.1) |
| Space held | panel entity is an electrical discharger | node search preview (§4.4) |
| Primary press/drag on a turret limit handle | turret selected | edit rotation limits (§5.1) |
| `Use` binding | default mode, no text focus, dummy present | open highlighted item / close opened item (§7.1) |
| Escape | dummy present | close opened item (§7.4) |
| Primary press / secondary click outside UI and inventory | item opened, not wiring, no dragged prefab, nothing placing | close opened item (§7.1) |
| Ctrl + click / Ctrl + drag (≥ 20·s px) on an occupied slot | sub editor | delete the item (§7.5) |
| Double click on an item in a slot | default mode | delete the item (§7.5) |
| Drag an item out of a slot onto the entity menu / elsewhere | sub editor | remove / drop (§7.5) |
| Number keys 1–9, 0 | wiring mode, no text focus | choose wire entry 1–10 (§8) |
| Primary click on a wire entry | wiring mode | take / put away that wire (§8) |
| Secondary click | assembly save dialog open | close it (§9.7) |
| Primary click on the dialog background | assembly save dialog open | close it |
| File drop `.xml` | sub editor | paste assembly (§9.5) |

## Sounds

All are UI sounds (GL §12, `audio.md`); no world sounds.

| When | Sound |
|---|---|
| Tick boxes, buttons, drop-down entries, text-picker and wire-list entries, focusing text boxes, number-input ± | per GL §12 (`TickBox`, `Select`, `Increase`/`Decrease`) |
| Ctrl + click deletion of a slot item (not while dragging); double-click deletion | `PickItem` |
| Dropping dragged items outside slots | `PickItem` if removed (entity menu, wiring mode), else `DropItem` |
| Moving items between slots | inventory move sounds (INV) |
| Entity-menu and slot placement into containers | `02-entity-editing.md` §2.5 |

Linking, opening/closing items, the colour picker and assembly save/delete play nothing
beyond their buttons.

---

## Abyssal notes

- **Property catalog**: the original discovers properties by reflection. Abyssal needs an
  explicit, data-driven catalog per entity/component kind with: XML property name, value
  type, mark (E / IG / C + condition + anywhere), range, decimals, step, forced ±, max
  length, component label keys, fallback text tag, translation prefix, header key, text-key
  owner, default, saveable, instance-values and swap flags, in the order of Appendix A.
  The same catalog should drive `.sub` property reading/writing (part 06) so the two cannot
  disagree. Descriptions (English tooltip fallbacks written in the original's code) must
  not be copied: when no `sp.*` description text exists, show no tooltip (or an Abyssal
  i18n text written by us).
- **Threading** (`docs/ARCHITECTURE.md` §3): the panel lives on the client/UI thread and
  reads values from the editor's world through snapshots; every commit, multi-edit, undo,
  link toggle, reset, assembly instancing and container change is a command sent to the
  simulation thread, which applies it with the setter rules and reports the read-back
  value (needed for §3.3 step 4 and the tick-box refusal check).
- **Files**: assembly save and delete write into `LocalMods` inside the game install and
  update the player config — forbidden by `AGENTS.md` §5 ("never write into the game
  install") without a decision (below). Reading assemblies goes through the
  case-insensitive resolver.
- **Text-key owners** are needed only for label/tooltip lookup; the implementation keys the
  catalog by our own kind names and stores the owner string as data.
- Colour picker, number input, multi-select drop-down and the clipped scrolling strip are
  GUI components not yet in `gui-layout.md`; implement them in the GUI crate.
- Debug-build-only features (hide-in-menus tick box, `SpecialTag`, holdable pose
  properties, controller limb fields) are not reproduced unless the user decides
  otherwise.

## Test plan

Unit tests (hand-written fixtures):

1. Catalog order and headers: a fixture kind chain (derived with a header on its 3rd
   property, base with 2 properties) → list = derived 1–2, header, derived 3+, base
   properties under the same header; turret-like chain with two headers.
2. Admission (§1.1): conditional properties with each condition true/false, editor vs
   in-game, "anywhere".
3. Label/tooltip lookup (§2) against a fixture text table: owner key, `sp.` key, fallback
   tag, short key, camel-case fallback; derived-kind tooltip override.
4. Field values: dim-out rule; string list `;` refusal; flags drop-down options and value
   string; number-input button visibility rule.
5. Multi-edit (§3.4): item + structure share `HiddenInGame`; component index matching
   with two light components; wrong-type value → error, others still set.
6. Undo entries: receivers/old-value grouping; no entry for string lists; colour picker
   OK/Cancel.
7. Link toggle (§6.1) with linkable and non-linkable targets; allowed-link rule (§6.2)
   for each clause; `linked` writing filter (§6.4).
8. Assembly parsing (§9.2): fixture with a container holding two items (one slot "1;2"),
   a wire, a hidden entity → preview list and bounds.
9. Assembly document (§9.7): fixture selection of two items at known positions → origin
   offset (round-half-even case at exactly 8), hidden flags, root attributes, name
   validation (each invalid character, trailing dots/spaces).
10. Instancing (§9.4): free-id-block search; remap; move; wire rule.
11. Container tag probabilities (§4.6) incl. the running-max quirk; category → sub type.
12. Colour HSV round trip incl. black (hue −1) and grey.

`#[ignore]` install tests (`ABYSSAL_GAME_DIR`):

- Load all 49 vanilla assemblies: identifiers, display names (`EntityName.*` or `name`),
  preview counts and bounds; every child element resolves to a prefab.
- Every editable property of every vanilla item/structure/component prefab has a catalog
  entry; every `sp.*.name` key in the English texts maps to some catalog property (reports
  orphans such as `sp.structure.castshadows.name`).

Screenshot parity (1920×1080, s = 1): property panel of (a) a wall, (b) a junction box
(powered header grouping), (c) a coilgun (two headers), (d) a cabinet in an outpost module
with a layer (row order), (e) colour picker, (f) container tag picker, (g) assembly save
dialog, (h) wire picker panel, (i) planter editor.

Round trip: save an assembly from a selection in Abyssal and in the original from the same
sub; the documents must match element by element (after id remapping).

## UNVERIFIED

1. Property order = most specific kind first, declaration order (and the order between
   shared and client-only declarations of turrets and electrical dischargers): open the
   panel of a coilgun and of an electrical discharger in the original, compare row order
   with Appendix A.
2. `LightColor` label "set_color": select a lamp in the original editor and read the label
   of the colour row.
3. Row height E = 30 px at 1920×1080 (tick box row and number rows): measure on a
   screenshot of a wall's panel.
4. Clicking outside an opened cabinet always closes it, even over the cabinet itself:
   open a cabinet with the Use key, click on the cabinet's sprite (not on its window).
5. Container tag icon strip scrolling (only while hovered): hover a row with many items.
6. Assembly entry icon offset (origin-centred): compare the "Bilge Pump" entry icon with
   its placement preview.
7. Layer shift on saving: put two cabinets (one filled) on layers "A" and "B", select both
   (filled one first), save as assembly, inspect the `Layer` attributes in the file.
8. Clipboard after saving an assembly: save, then Ctrl+V — expect a copy of the saved
   selection.
9. Multi-edit error on `FriendlyTag`: select two turrets, type a friendly tag; expect a
   console error and the second turret unchanged.
10. String list edits not undoable: edit a button terminal signal, press Ctrl+Z (after 1 s);
    expect the previous unrelated command to be undone instead.
11. Wire double move when placing an assembly containing a wire with a connected end at a
    far position: place "Wired Diving Suit Lockers" far from the origin and check the wire
    item's position (debug draw).

## Decisions for the user

1. **Where assembly save/delete write.** Options: (a) disable both with an Abyssal message
   (assemblies remain usable); (b) write into an Abyssal-owned local-mods folder that
   Abyssal loads in addition to `LocalMods` (the original will not see these
   assemblies); (c) allow writing into `LocalMods` and `config_player.xml` as an explicit,
   opt-in exception to "never write into the install" (full compatibility). Recommended:
   decide together with the same question for sub saving (part 06) and the Workshop menu
   (`workshop-menu.md` §12.3); for assemblies alone, (c) opt-in, defaulting to (b).
2. **Reproduce harmful editor quirks or fix them?** (layer shift on assembly save, clipboard
   overwritten by assembly save, `FriendlyTag` multi-edit error, string lists not undoable,
   "click anywhere closes the opened item", "set_color" label). None of them changes file
   compatibility beyond the `Layer` values of saved assemblies. Recommended: fix all except
   the label text and the close-on-click behaviour (visible UI parity), and list the fixes
   as documented deviations.
3. **Debug-only original features** (assembly "hide in menus" tick box, `SpecialTag` and the
   holdable pose properties in the panel). Recommended: hide them like the release build;
   optionally expose the hide-in-menus tick box when the debug console's debug-draw flag is
   on.

## Findings for other specs

Items for specs outside `sub-editor/` applied 2026-12-21 (status per item: `README.md` §8).
Items addressed to other parts of this spec were not part of that pass.

- `circuit-box.md` §8.7 does not say which property set the component panel uses, that it
  dims default values, that it is read-only while locked, or that holdables are skipped —
  see §10 here.
- `machine-interfaces.md` §17 lists the in-game property editor as a follow-up: its layout
  and rules are §4.8 here (built by the shared property list of §3).
- `gui-layout.md` has no number input (it lives in `campaign-setup.md` §5.4), no colour
  picker (§3.7 here), no multi-select drop-down details; worth moving there.
- `02-entity-editing.md` (undo keys): the undo/redo key handler also accepts a focused text
  box when it is a **direct child** of the property panel frame; no field is (fields are
  nested in lists), so undo keys do nothing while any field is focused (derived) — part 01/
  02 should state it.
- `02-entity-editing.md` §2.5 mentions "the assembly's preview" as cursor: it is drawn in
  screen space at the mouse with each preview entity's prefab placement preview at its
  unscaled rect offset (y flipped), i.e. at world size regardless of zoom (derived).
- `submarine-format.md` §3.1 lists `linked` for structures, items and hulls; the writer
  (§6.4 here) filters by saved state, removed state and outpost-ness — part 06 should
  include that filter.

## Ledger notes (applied 2026-12-21)

All status `studying` unless the entry is already further; note text as given.

- `ledger/serialization.toml`:
  - `C/Serialization/SerializableEntityEditor.cs`: "Sub editor: property list builder,
    fields, multi-edit, text picker, undo buffering. (spec:
    docs/specs/sub-editor/03-properties.md §1–3)".
  - `S/Serialization/SerializableProperty/SerializableProperty.cs`: "Sub editor: property
    discovery order, headers, value setting from strings/objects, reset deserialisation.
    (spec: docs/specs/sub-editor/03-properties.md §1, §3.3, §4.7)".
  - `S/Serialization/Editable/Editable.cs`, `S/Serialization/Editable/ConditionallyEditable.cs`:
    "Sub editor: editability marks and conditions. (spec: docs/specs/sub-editor/03-properties.md §1.1–1.2)".
- `ledger/items.toml`:
  - `C/Items/Item.cs`: "Sub editor: item property panel, container tag picker, HUD layout
    in the editor. (spec: docs/specs/sub-editor/03-properties.md §4)".
  - `S/Items/Item.cs`: "Sub editor: editable item properties, Tags setter, reset to prefab.
    (spec: docs/specs/sub-editor/03-properties.md §4.5, §4.7, App. A)".
  - `C/Items/Components/ItemComponent.cs`, `S/Items/Components/ItemComponent.cs`: "Sub
    editor: component lists, required-items rows, component reset. (spec:
    docs/specs/sub-editor/03-properties.md §4.3, §4.7)".
  - `C/Items/Components/Turret.cs`: "Sub editor: rotation-limit handles. (spec:
    docs/specs/sub-editor/03-properties.md §5.1)".
  - `C/Items/Components/Signal/CustomInterface.cs`, `C/Items/Components/Machines/Controller.cs`,
    `C/Items/Components/ItemLabel.cs`: "Sub editor: panel additions / extra picker entries.
    (spec: docs/specs/sub-editor/03-properties.md §3.6, §4.4)".
  - `C/Items/Components/Planter.cs`: "Sub editor: planter editor dialog. (spec:
    docs/specs/sub-editor/03-properties.md §7.6)".
  - `S/Items/ContainerTagPrefab.cs`: "Sub editor: tag categories, sub-type match, item
    probabilities. (spec: docs/specs/sub-editor/03-properties.md §4.6)".
  - `C/Items/Inventory.cs`, `C/Items/CharacterInventory.cs`: "Sub editor: slot deletion,
    drop/remove rules, hidden character inventory. (spec:
    docs/specs/sub-editor/03-properties.md §7.3, §7.5)".
  - `S/Items/Components/Signal/CircuitBox.cs`: "Sub editor: editor checks. (spec:
    docs/specs/sub-editor/03-properties.md §10)".
  - Every component file named in Appendix A (`S/Items/Components/**`, plus client
    `ItemLabel.cs`, `ElectricalDischarger.cs`, `Turret.cs`): "Sub editor: editable property
    catalog. (spec: docs/specs/sub-editor/03-properties.md App. A)".
- `ledger/map.toml`:
  - `C/Map/MapEntity.cs`: "Sub editor: panel lifetime/placement, link gesture and drawing.
    (spec: docs/specs/sub-editor/03-properties.md §4.1–4.2, §6)".
  - `S/Map/MapEntity.cs`: "Sub editor: link lists, `linked` writing, editable map-entity
    properties, entity list loading for assemblies. (spec: docs/specs/sub-editor/03-properties.md §6, §9.4, App. A)".
  - `C/Map/Structure.cs`, `S/Map/Structure.cs`: "Sub editor: structure panel, reset,
    editable properties. (spec: docs/specs/sub-editor/03-properties.md §4.7, App. A)".
  - `S/Map/MapEntityPrefab.cs`: "Sub editor: allowed-link rule. (spec:
    docs/specs/sub-editor/03-properties.md §6.2)"; `C/Map/MapEntityPrefab.cs`: "Sub
    editor: assembly placement uses generic placement. (spec: … §9.4)".
  - `S/Map/ItemAssemblyPrefab.cs`, `C/Map/ItemAssemblyPrefab.cs`: "Sub editor: assembly
    format, preview, icon, instancing, saving, deletion. (spec:
    docs/specs/sub-editor/03-properties.md §9)".
  - `S/Map/Entity.cs`: "Sub editor: free id block for assembly instancing. (spec: … §9.4)".
- `ledger/screens.toml`: `C/Screens/SubEditorScreen.cs`: "Sub editor: colour picker, wire
  picker panel, open/close items, container placement hooks, assembly save dialog/paste/
  inventory load. (spec: docs/specs/sub-editor/03-properties.md §3.7, §7–9)".
- `ledger/root.toml`: `C/SubEditorCommands.cs`: "Sub editor: property command contents.
  (spec: docs/specs/sub-editor/03-properties.md §3.5)".
- `ledger/contentmanagement.toml`: `S/ContentManagement/ContentFile/ItemAssemblyFile.cs`,
  `C/ContentManagement/ContentPackage/ModProject.cs`,
  `C/ContentManagement/ContentPackageManager.cs`: "Sub editor: assembly content type and
  local package creation. (spec: docs/specs/sub-editor/03-properties.md §9.1, §9.7)".
- `ledger/gui.toml`: `C/GUI/GUIColorPicker.cs` (§3.7), `C/GUI/GUINumberInput.cs` (§3.2
  button visibility), `C/GUI/Widget.cs` (§5.1), `C/GUI/GUI.cs` (§2 component labels),
  `C/GUI/HUDLayoutSettings.cs` (§7.1 closing rule): "Sub editor: … (spec:
  docs/specs/sub-editor/03-properties.md §N)".
- `ledger/characters.toml`: `C/Characters/CharacterHUD.cs`: "Sub editor: opened-item HUD
  drawing. (spec: … §7.3)".
- `ledger/circuitbox.toml`: `C/CircuitBox/CircuitBoxComponent.cs`: "Sub editor: component
  panel in editors. (spec: … §10)".
- `ledger/utils.toml`: `S/Utils/SafeIO.cs` (§9.7 invalid characters), `C/Utils/ToolBox.cs`
  (§3.7 RGB→HSV), `L/Utils/MathUtils.cs` (§9.7 rounding): "Sub editor: … (spec: …)".
- `L/Extensions/StringFormatter.cs`: no ledger entry found; add one (`ledger/utils.toml`)
  with "Sub editor: camel-case label fallback, undo value formats. (spec: … §2, §3.5)".

---

## Appendix A. Editable property catalog (1.15.40.0, release build)

Notation per property: `Name` type mark [default; flags]. Marks: E, IG, C(cond[, anywhere])
(§1.1). Mark arguments: `a…b` range (int or float), `dec n` decimals (default 1), `step s`,
`±` forced buttons, `max len n`, `labels Min/Max` (`editable.minvalue`/`editable.maxvalue`),
`fallback key`. Flags: `nosave` = not written to files; `inst` = always use instance values;
`swap` = transfer to a swapped item; `tt=T` translation prefix; `HEADER key`. Kinds are
listed with their text-key owner name; a kind's list = its own properties, then those of
its more general kinds (arrow) — §1.3. "i32max"/"f32max" = the type's maximum.

**Map entities** (owner `MapEntity`; after every item, structure and hull list):
`DisallowedUpgrades` string E [""]; `SpriteDepth` float E 0.001…0.999 dec 3 [unset];
`Scale` float E 0.01…10 dec 3 step 0.1 [1] (redefined by items and structures, see below);
`HiddenInGame` bool E [false].

**Item** (owner `Item`) → map entity: `DescriptionTag` string C(server) [""; inst];
`NonInteractable` bool E [false; inst]; `NonPlayerTeamInteractable` bool E [false; inst];
`AllowSwapping` bool C(swappable) [provider default; inst]; `Rotation` float
C(rotatable) dec 3 ± step 0.1 [0]; `ImpactTolerance` float C(impacts) 0…100 [0];
`ImpactDamage` float C(impacts) 0…100 [0]; `ImpactDamageProbability` float C(impacts)
0…1 [1]; `Scale` (map-entity mark, item position); `SpriteColor` colour E [white];
`InventoryIconColor` colour C(pickable) [white]; `ContainerColor` colour C(pickable)
[white]; `OffsetOnSelectedMultiplier` float C(turret) [1]; `Condition` float E [unset;
nosave]; `InvulnerableToDamage` bool E [false]; `Tags` string E [""] (§4.5);
`DisplaySideBySideWhenLinked` bool E [false].

**Structure** (owner `Structure`) → map entity: `Indestructible` bool C(has-body) [false];
`DisableCollision` bool C(body-by-default) [false]; `CastShadow` bool C(has-body) [false];
`MaxHealth` float C(has-body) min 0 [100]; `SpriteColor` colour E [white]; `UseDropShadow`
bool C(has-body) [false]; `DropShadowOffset` 2-vector C(has-body) [0,0]; `Scale`
(map-entity mark, structure position); `Rotation` float C(rotatable) dec 3 ± step 0.1 [0];
`TextureScale` 2-vector E 0.01…10 dec 3 step 0.1 [1,1; nosave]; `TextureOffset` 2-vector E
± step 1 [0,0]; `NoAITarget` bool E [false].

**Any component** (owner `ItemComponent`; last in every component list): `PickingTime`
float E [0; nosave]; `CanBePicked` bool E [false; nosave]; `LockGuiFramePosition` bool
C(server, anywhere) [false]; `GuiFrameOffset` point C(server, anywhere) [0,0];
`AllowInGameEditing` bool E [true; nosave]; `Msg` string E [""; tt=ItemMsg].

**Powered device** (owner `Powered`) → any component: `MinVoltage` float E [0.5; HEADER
`sp.powered.propertyheader`]; `PowerConsumption` float E [0]; `VulnerableToEMP` bool E
[true].

Components → any component (unless an arrow says otherwise):

- `ArithmeticComponent` (adder, subtract, multiply, divide…): `ClampMax` float IG
  −999999…999999 [999999; inst]; `ClampMin` float IG −999999…999999 [−999999; inst];
  `TimeFrame` float IG dec 2 [0; inst].
- `BooleanOperatorComponent` (and, or, xor): `TimeFrame` float IG dec 2 [0; inst];
  `MaxOutputLength` int E [200; nosave]; `Output` string IG ["1"; inst]; `FalseOutput`
  string IG ["0"; inst].
- `ButtonTerminal`: `Signals` string list E [empty; inst]; `ActivatingItems` string E [""; inst].
- `CircuitBox`: `Locked` bool E [false].
- `ColorComponent`: `UseHSV` bool IG [false; inst].
- `ConcatComponent` → `StringComponent` → any: `MaxOutputLength` int E [256; nosave];
  `Separator` string IG [""; nosave]; then `StringComponent`: `TimeFrame` float IG dec 2
  [0; inst]. (`ConcatComponent` is the only vanilla string component.)
- `ConnectionPanel`: `Locked` bool E [false; inst].
- `ConnectionSelectorComponent` (multiplexer, demultiplexer): `SelectedConnection` int IG
  [0; inst]; `WrapAround` bool IG [true; inst]; `SkipEmptyConnections` bool IG [true; inst].
- `Controller`: `IsToggle` bool E [false; nosave, inst]; `Output` string C(has-panel,
  anywhere) ["1"; inst]; `FalseOutput` string C(toggle-controller, anywhere) ["0"; inst];
  `State` bool C(toggle-controller) [false; nosave, inst].
- `CustomInterface` elements (§4.4): `Label` string E [""; nosave; tt=Label.]; `Signal`
  string E ["1"; nosave].
- `Deconstructor` → powered: `DeconstructionSpeed` float E 0.1…1000 [1].
- `DelayComponent`: `Delay` float IG 0…60 dec 2 [1; inst]; `ResetWhenSignalReceived` bool
  IG [false; inst]; `ResetWhenDifferentSignalReceived` bool IG [false; inst].
- `DockingPort`: `MainDockingPort` bool E [false]; `ApplyEffectsOnDocking` bool E [true;
  nosave]; `ForceDockingDirection` enum (None, Top, Bottom, Left, Right) E [None; nosave].
- `Door` → pickable → any: `OpeningSpeed` float E [3]; `ClosingSpeed` float E [3];
  `ToggleCoolDown` float E [1]; `IsOpen` bool E [false]; `ToggleWhenClicked` bool
  C(integrated-buttons) [true; nosave]; `UseBetweenOutpostModules` bool E [true; inst];
  `BotsShouldKeepOpen` bool E [false; nosave, inst].
- `ElectricalDischarger` → powered: `Range` float E 0…5000 [500; nosave];
  `RangeMultiplierInWalls` float E 0…1000 [25; nosave]; `RaycastRange` float E 0…5000 [0;
  nosave]; `DischargeDuration` float E 0…60 dec 2 step 0.1 [0.25; nosave]; `Reload` float
  E 0…60 dec 2 step 0.1 [0.25; nosave]; `MainArcVariance` float E 0…1 dec 2 step 0.01 [0.5;
  nosave]; `ChildArcVariance` float E 0…1 dec 2 step 0.01 [0.25; nosave];
  `ChildArcVarianceAcrossStructures` float E 0…1 dec 2 step 0.01 [0.05; nosave];
  `OutdoorsOnly` bool E [false]; then (client-side declarations, order **UNVERIFIED** 1)
  `ElectricityScale` 2-vector E dec 2 [1,1; nosave]; `ElectricityScaleRandomMultiplier`
  2-vector E dec 2 [0.5,2; nosave]; `ElectricityColor1` colour E [173,216,230,255];
  `ElectricityColor2` colour E [white]; `SparkParticleSize` 2-vector E [0.3,0.3; nosave];
  `SmokeParticleSize` 2-vector E [1,1; nosave]; `SparkParticleColorMultiplier` colour E
  [white; nosave]; `SparkParticleInterval` float E [50; nosave]; `SparkParticleLifetime`
  float E [0; nosave].
- `Engine` → powered: `MaxForce` float E 0…10000000 [500]; `PropellerPos` 2-vector E [0,0];
  `DisablePropellerDamage` bool E [false]; `DisablePropellerParticles` bool E [false];
  `RotationAffectsThrustDirection` bool E [true; inst].
- `EntitySpawnerComponent`: `ItemIdentifier` string E [""]; `SpeciesName` string E [""];
  `OnlySpawnWhenCrewInRange` bool E [true]; `CrewAreaShape` enum (Rectangle, Circle) E
  [Rectangle]; `CrewAreaBounds` 2-vector E 0…i32max step 10 [500,500]; `CrewAreaRadius`
  float E 0…i32max step 10 [500]; `CrewAreaOffset` 2-vector E i32min…i32max step 10 [0,0];
  `SpawnAreaShape` enum E [Rectangle]; `SpawnAreaBounds` 2-vector E 0…i32max step 10
  [500,500]; `SpawnAreaRadius` float E 0…i32max step 10 [500]; `SpawnAreaOffset` 2-vector E
  i32min…i32max step 10 [0,0]; `SpawnTimerRange` 2-vector E i32min…i32max step 1 [10,40];
  `SpawnAmountRange` 2-vector E 1…i32max step 1 dec 0 [1,3]; `MaximumAmount` int E
  0…i32max [8]; `MaximumAmountInArea` int E 0…i32max [8]; `MaximumAmountRangePadding` float
  E 0…i32max step 10 [500]; `PreloadCharacter` bool E [false];
  `AffectedByPvPSpawnMonstersSetting` bool E [false].
- `EqualsComponent` (equals, greater): `MaxOutputLength` int E [200; nosave]; `Output`
  string IG ["1"; inst]; `FalseOutput` string IG ["0"; inst]; `Value1` string IG [""; inst];
  `Value2` string IG [""; inst]; `TimeFrame` float IG dec 2 [0; inst].
- `ExponentiationComponent`: `Exponent` float IG [1; nosave, inst].
- `Fabricator` → powered: `FabricationSpeed` float E 0.1…1000 [1].
- `Holdable` → pickable → any: `DisallowAttachingOverTags` string E [""];
  `EquipRotationDegrees` float E [90; nosave]; `EquipRotationDuration` float E [0.15;
  nosave]; `SpriteDepthWhenDropped` float C(attachable) 0…0.999 dec 3 [0.55; nosave];
  `MsgWhenDropped` string E [""; tt=ItemMsg]; `CanBeUnheld` bool E [true].
- `ItemContainer`: `ContainableRestrictions` string E [""]; `AutoFill` bool E [true].
- `ItemLabel`: `Text` string E max len 100 [""; tt=Label.; inst]; `IgnoreLocalization` bool
  E [false]; `TextColor` colour E [0,0,0,255; inst]; `TextScale` float E 0…10 [1; inst];
  `Scrollable` bool E [false].
- `LightComponent` → powered: `Range` float E 0…2048 [100; inst]; `CastShadows` bool E
  [true; inst]; `DrawBehindSubs` bool E [false; inst]; `IsOn` bool E [false; inst];
  `Flicker` float E [0; nosave]; `FlickerSpeed` float E [1; nosave]; `PulseFrequency` float
  E [0]; `PulseAmount` float E 0…1 dec 2 [0]; `BlinkFrequency` float E [0]; `LightColor`
  colour IG fallback `connection.setcolor` [white; inst].
- `MeleeWeapon` → holdable: `Swing` bool E [true; nosave]; `SwingPos` 2-vector E [2,0;
  nosave]; `SwingForce` 2-vector E [3,−1; nosave].
- `MemoryComponent`: `MaxValueLength` int E [200; nosave]; `Value` string IG [""; inst];
  `Writeable` bool E [true; inst].
- `MiniMap` → powered: `RequireWaterDetectors` bool E [false]; `RequireOxygenDetectors`
  bool E [true]; `ShowHullIntegrity` bool E [true]; `EnableHullStatus` bool E [true];
  `EnableElectricalView` bool E [true]; `EnableItemFinder` bool E [true].
- `ModuloComponent`: `Modulus` float IG [1; nosave, inst].
- `MotionSensor`: `Target` flags enum (Human, Monster, Wall, Pet, Submarine, Outpost) IG
  [Any = Human|Monster|Wall|Pet; inst]; `TargetCharacters` string E [""; inst];
  `IgnoreDead` bool IG [false; inst]; `RangeX` float IG [0; inst]; `RangeY` float IG [0;
  inst]; `DetectOffset` 2-vector IG [0,0]; `UpdateInterval` float E 0.1…100 dec 2 [0.1;
  inst]; `MaxOutputLength` int E [200; nosave]; `Output` string IG ["1"; inst];
  `FalseOutput` string IG ["0"; inst]; `MinimumVelocity` float IG dec 3 [0; inst].
- `NameTag`: `WrittenName` string IG max len 32 [""; nosave, inst].
- `NotComponent`: `ContinuousOutput` bool IG [false; inst].
- `OscillatorComponent`: `OutputType` enum (Pulse, Sawtooth, Sine, Square, Triangle) IG
  [Pulse; inst]; `Frequency` float IG dec 2 [1; inst].
- `OxygenGenerator` → powered: `GeneratedAmount` float E [400; inst].
- `Planter` → pickable → any: `CurrentWater` float E [0]; `Fertilizer` float E [0].
- `PowerContainer` → powered: `MaxOutPut` float E [10]; `Capacity` float E [10]; `Charge`
  float E [0]; `MaxRechargeSpeed` float E [10]; `RechargeSpeed` float E [0]; `Efficiency`
  float E 0…1 dec 2 [0.95]; `FlipIndicator` bool E [false].
- `PowerTransfer` → powered: `CanBeOverloaded` bool E [true]; `OverloadVoltage` float E
  min 1 [2]; `FireProbability` float E 0…1 [0.15].
- `Propulsion`: `Force` float E −1000…1000 [0; nosave]; `FixedForce` 2-vector E [0,0;
  nosave]; `MaxVelocity` float E 0…64 [64; nosave].
- `Pump` → powered: `MaxFlow` float E [80; nosave, inst]; `IsOn` bool E [true; inst].
- `Quality`: `QualityLevel` int E 0…3 [0].
- `RangedWeapon`: `Penetration` float E 0…1 [0].
- `Reactor` → `ReactorBase` → powered: `MeltdownDelay` float E 0…f32max [120]; `FireDelay`
  float E 0…f32max [30]; `ExplosionDamagesOtherSubs` bool E [true]; then `ReactorBase`:
  `MaxPowerOutput` float E 0…f32max [10000; inst]; `FuelConsumptionRate` float E 0…1000
  dec 3 [0.2].
- `RegExFindComponent`: `MaxOutputLength` int E [200; nosave]; `Output` string IG ["1";
  inst]; `UseCaptureGroup` bool IG [false; inst]; `OutputEmptyCaptureGroup` bool IG [false;
  inst]; `FalseOutput` string IG ["0"; inst]; `ContinuousOutput` bool IG [true; inst];
  `Expression` string IG [""; inst].
- `RelayComponent` → `PowerTransfer` → powered: `MaxPower` float E [1000]; `IsOn` bool IG
  [true; inst]; then the power-transfer properties.
- `Repairable`: `DeteriorationSpeed` float E 0…100 dec 2 [0]; `MinDeteriorationDelay` float
  E 0…1000 dec 2 [0]; `MaxDeteriorationDelay` float E 0…1000 dec 2 [0];
  `MinDeteriorationCondition` float E 0…100 [50]; `RepairThreshold` float E 0…100 [80];
  `MaxStressDeteriorationMultiplier` float E 0…1000 dec 2 [1];
  `StressDeteriorationThreshold` float E 0…1000 dec 2 [0.5];
  `StressDeteriorationIncreaseSpeed` float E 0…1000 dec 2 [0.1];
  `StressDeteriorationDecreaseSpeed` float E 0…1000 dec 2 [0.1]; `FixDurationLowSkill`
  float E 0…100 [100]; `FixDurationHighSkill` float E 0…100 [10].
- `RepairTool`: `BarrelRotation` float E 0…360 labels Min/Max [0; nosave].
- `SignalCheckComponent`: `MaxOutputLength` int E [200; nosave]; `Output` string IG ["1";
  inst]; `FalseOutput` string IG ["0"; inst]; `TargetSignal` string IG [""; inst].
- `SmokeDetector`: `MaxOutputLength` int E [200; nosave]; `Output` string IG ["1"; inst];
  `FalseOutput` string IG ["0"; inst].
- `Sonar` → powered: `UseTransducers` bool E [false; nosave]; `CenterOnTransducers` bool E
  [false; nosave]; `HasMineralScanner` bool E [false; nosave].
- `Steering` → powered: `NeutralBallastLevel` float E 0…1 dec 4 [0.5].
- `Terminal`: `WelcomeMessage` string IG [""; tt=terminalwelcomemsg.; inst];
  `UseMonospaceFont` bool E [false; inst]; `TextColor` colour E [50,205,50,255; inst];
  `LineStartSymbol` string E ["> "]; `Readonly` bool E [false].
- `TriggerComponent`: `Force` float E [0; inst]; `DirectionalForce` 2-vector E [0,0; inst];
  `RelativeDirectionalForce` bool E [false; inst]; `VerticalForce` bool E [true; inst];
  `HorizontalForce` bool E [true; inst]; `DistanceBasedForce` bool E [false; inst];
  `ForceFluctuation` bool E [false; inst]; `Radius` float E [0]; `Width` float E [0];
  `Height` float E [0]; `BodyOffset` 2-vector E [0,0].
- `TrigonometricFunctionComponent`: `UseRadians` bool IG [false; inst].
- `Turret` → powered: `Reload` float E 0…1000 dec 3 [5; nosave]; `ShotsPerBurst` int E
  1…100 [1; nosave]; `DelayBetweenBursts` float E 0…1000 dec 3 [0; nosave];
  `RetractionDurationMultiplier` float E 0…10 dec 2 step 0.1 [1; nosave]; `RecoilTime`
  float E 0…10 dec 2 step 0.1 [0.1; nosave]; `RetractionDelay` float E 0…1000 dec 2 step
  0.1 [0; nosave]; `RotationLimits` 2-vector E labels Min/Max [0,0; inst];
  `SpringStiffnessLowSkill` float E 0…1000 dec 2 [5; nosave]; `SpringStiffnessHighSkill`
  float E 0…1000 dec 2 [2; nosave]; `SpringDampingLowSkill` float E 0…1000 dec 2 [50;
  nosave]; `SpringDampingHighSkill` float E 0…1000 dec 2 [10; nosave];
  `RotationSpeedLowSkill` float E 0…100 dec 2 [1; nosave]; `RotationSpeedHighSkill` float E
  0…100 dec 2 [5; nosave]; `HudTint` colour E [0,0,0,0; swap]; `AutoOperate` bool E [false;
  swap; HEADER `sp.turret.AutoOperate.propertyheader`]; `AllowAutoOperateWithWiring` bool
  E [false; swap]; `RandomAimAmount` float E [0; swap]; `RandomAimMinTime` float E [0;
  swap]; `RandomAimMaxTime` float E [0; swap]; `RandomMovement` bool E [false; swap];
  `AimDelay` bool E [false; swap]; `TargetCharacters` bool E [true; swap]; `TargetMonsters`
  bool E [true; swap]; `TargetHumans` bool E [true; swap]; `TargetSubmarines` bool E [true;
  swap]; `TargetItems` bool E [true; swap]; `FriendlyTag` identifier E [""; swap];
  `FriendlyTeamType` enum (OwnSub, Team1, Team2, FriendlyNPC, NoneTeam) E [OwnSub; swap];
  `BarrelPos` 2-vector E step 1 dec 0 [0,0; nosave]; `MaxChargeTime` float E step 1 [0;
  nosave]; `FiringOffset` 2-vector E step 1 dec 0 [0,0; nosave]; `AlternatingFiringOffset`
  bool E [false; nosave]; `LaunchImpulse` float E [0; nosave]; `Spread` float E [0;
  nosave]; then (client-side declarations, order **UNVERIFIED** 1) `RecoilDistance` float E
  min 0 [0; nosave]; `SpinningBarrelDistance` float E min 0 [0; nosave]. Grouping (§1.3):
  no header: `Reload` … `HudTint`; "Auto Operate": `AutoOperate` … `Spread` (and the two
  client-side ones if they come after); "Power Component": the powered and any-component
  properties.
- `Vent`: `LinkWithOtherVentsIdOrTag` string E [""].
- `WaterDetector`: `MaxOutputLength` int E [200; nosave]; `Output` string IG ["1"; inst];
  `FalseOutput` string IG ["0"; inst].
- `WifiComponent`: `Range` float E [20000; nosave, inst]; `Channel` int IG [0; inst];
  `AllowCrossTeamCommunication` bool E [false; inst]; `LinkToChat` bool C(wifi-chat,
  anywhere) [false; nosave, inst]; `MinChatMessageInterval` float E [1];
  `DiscardDuplicateChatMessages` bool E [false].
- `Wire`: `Width` float E 0.01…10 dec 2 [0.3; nosave]; `NoAutoLock` bool E [false; inst];
  `UseSpriteDepth` bool E [false].

Kinds not listed have no editable properties of their own (they show the lists of their
more general kinds; a component with no marked property at all and no required items gets
no section, §4.3). Hulls: part 04 (`RoomName` with `tt=RoomName.`, `AmbientLight`,
`IsWetRoom`, `AvoidStaying`, then the map-entity properties).
