# GUI component model and layout (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes how the original
client positions and sizes UI elements, how the common component types look and react
to the mouse, how they are drawn and in which order, how layouts are built from XML
(`MenuContent.xml`, credits) and which UI sounds they trigger. Written in our own words;
no code copied. Style files, fonts, scale factors, text layout and named colours are in
`ui-style.md` and are only referenced here. Facts marked "derived" follow from reading
the code and have not been seen on screen yet.

Path abbreviations: `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`S/` = `Barotrauma/BarotraumaShared/SharedSource/`, `L/` = `Libraries/`,
`M/` = `Libraries/MonoGame.Framework/Src/MonoGame.Framework/`.

## Sources

- `C/GUI/RectTransform.cs` (anchors, pivots, sizes, offsets, child order)
- `C/GUI/GUICanvas.cs` (root canvas, resolution change)
- `C/GUI/GUIComponent.cs` (base component, states, colours, drawing, tooltips, XML loading)
- `C/GUI/GUILayoutGroup.cs`, `C/GUI/GUIFrame.cs`, `C/GUI/GUIImage.cs`,
  `C/GUI/GUITextBlock.cs`, `C/GUI/GUIButton.cs`, `C/GUI/GUITickBox.cs`,
  `C/GUI/GUIRadioButtonGroup.cs`, `C/GUI/GUIScrollBar.cs`, `C/GUI/GUIListBox.cs`,
  `C/GUI/GUIDropDown.cs`, `C/GUI/GUITextBox.cs`, `C/GUI/GUIMessageBox.cs`,
  `C/GUI/GUICustomComponent.cs`, `C/GUI/GUIProgressBar.cs`
- `C/GUI/UISprite.cs`, `C/GUI/ComponentStyle.cs`, `C/GUI/GUIStyle.cs` (style application)
- `C/GUI/GUI.cs` (update list, draw order, mouse-on rule, cursor, tooltip call, sampler,
  sound type enum, rectangle drawing)
- `C/Fonts/ScalableFont.cs` (per-line alignment, strikethrough)
- `S/Sprite/Sprite.cs`, `C/Sprite/Sprite.cs` (sprite element attributes, tiling)
- `C/Utils/TextureLoader.cs` (no premultiplication)
- `C/PlayerInput.cs` (button down / held / clicked semantics, wheel)
- `C/GameMain.cs` (per-frame order), `C/Screens/Screen.cs`,
  `C/Screens/MainMenuScreen/MainMenuScreen.cs` (remote menu content, sprite batch begin),
  `C/Screens/CreditsPlayer.cs` (credits from XML)
- `C/Sounds/SoundPlayer.cs`, `C/Sounds/SoundPrefab.cs` (UI sounds)
- `S/Utils/ToolBox.cs` (easing curves), `S/Serialization/XMLExtensions.cs` (inner text)
- `S/Text/RichString.cs` (plain vs rich strings)
- `L/BarotraumaLibs/BarotraumaCore/Extensions/PointExtensions.cs`, `RectangleExtensions.cs`,
  `L/BarotraumaLibs/BarotraumaCore/Utils/MathUtils.cs` (alignment flags, rounding helpers)
- `L/XNATypes/Color.cs`, `Rectangle.cs`, `MathHelper.cs` (MIT, Mono.Xna team: colour
  multiply, rectangle centre/contains/intersect, clamp order)
- `M/Graphics/SpriteBatch.cs`, `M/Graphics/States/BlendState.cs` (default blend state)
- Install: `Content/UI/style.xml`, `Content/UI/MenuContent.xml`, `Content/Texts/Credits.xml`,
  `Content/Sounds/sounds.xml`

Related specs: `ui-style.md` (style files §1, `Size` children §1.4, fonts §2, scale §3,
text layout §4, colours §5), `xml-reading.md` (attribute parsing), `texts.md` §4 (rich
text tags), `settings.md` §6 (slider/dropdown semantics in the settings menu).

## 1. Conventions

- All rectangles are integer pixels: x, y, width, height. Right = x + width, bottom =
  y + height. Centre = (x + width/2, y + height/2) with integer division.
- "Contains a point" is inclusive on the left/top edge and exclusive on the right/bottom
  edge. Mouse positions are floats compared directly.
- Multiplying an integer size by a float factor truncates toward zero per axis.
- Clamping to [min, max] applies max first, then min, so min wins when min > max.
- `round` without qualifier means .NET default rounding: half to even.
- **Colour × factor** multiplies **only the alpha channel** (truncated); RGB stay. This is
  a modification in the bundled XNA types. Many draw calls use "colour × (A/255)", which
  therefore gives alpha = trunc(A × A/255) (e.g. 242 → 229, 204 → 163, 128 → 64) and
  unchanged RGB.
- **Blending**: the GUI sprite batch is begun without an explicit blend state, and the
  bundled MonoGame fork's default is **non-premultiplied** alpha blending (colour =
  src.rgb × src.a + dst.rgb × (1 − src.a); alpha = src.a + dst.a × (1 − src.a)). Textures
  are uploaded without premultiplication. The sprite colour modulates the texel per
  channel (texel × colour/255). This settles the mechanism left UNVERIFIED in
  `ui-style.md` §2.5 (straight-alpha text).
- Sampler for GUI drawing: `ui-style.md` §2.5 (linear, wrap, LOD bias −0.8). Scissor
  testing is always enabled; the default scissor rectangle is the whole viewport.
- Filled rectangles are drawn as a 1×1 white texture stretched over the rectangle.
  Outline rectangles are four bars of a given thickness drawn inside the rectangle
  (left bar full height, top and bottom bars from x + t to the right edge, right bar
  between them).

## 2. Rect transforms

Every component owns a rect transform: a node in a tree that yields the component's
screen rectangle. The tree is the component hierarchy (a component's children are the
components whose transforms are children of its transform).

### 2.1 Roots, UI rectangle and the canvas

- **UI rectangle** = (0, 0, UI width, screen height); UI width per `ui-style.md` §3
  (equals screen width except on ultrawide, where it is trunc(H × 16/9)).
- A transform without a parent uses the UI rectangle as its parent rectangle (for
  anchoring and relative offsets) and the UI rectangle's size as its parent size (for
  relative sizes). On ultrawide, parentless elements are therefore laid out inside the
  left 16:9 part of the screen.
- **Canvas**: a single root transform. Its relative size is (screen width / UI width, 1)
  of the UI rectangle, so its rectangle is the whole screen. For **its children**,
  relative sizes are computed against the UI rectangle size (UI width × H) while anchors
  and offsets use the canvas rectangle (whole screen). So a canvas child with relative
  width 0.5 anchored at `Center` is half the 16:9 width, centred on the whole screen.
- The canvas does not keep its children alive or draw/update them: screens add their
  own root components to the frame's update list (§5). Its child list matters only for
  the resolution change (§2.6).

### 2.2 Size

Each transform has: a relative size (default (1,1)), a non-scaled absolute size, an
optional min size (default (0,0)), an optional max size (default (int max, int max)), a
scale basis (default `Normal`), a fixed-size flag (default off) and a local scale
(default (1,1)).

- **Size from relative size**: base = the parent's non-scaled size (root or canvas child:
  UI rectangle size). The scale basis modifies the base:
  `Normal` (W, H); `BothWidth` (W, W); `BothHeight` (H, H); `Smallest` both = min(W, H);
  `Largest` both = max(W, H). Then size = trunc(base × relative) per axis, clamped to
  [min, max].
- **Relative size from absolute size**: when an absolute size is set (creation with an
  absolute size, explicit resize, setting the non-scaled size), the relative size is
  recomputed as size / parent size, using the plain parent size (scale basis ignored).
  Setting the non-scaled size clamps it to [min, max] first.
- An element created with an absolute size is therefore **not** fixed: it keeps its
  proportion of the parent and resizes with it, unless the fixed-size flag is set.
  (With a non-`Normal` scale basis, creation by absolute size immediately re-derives the
  size from the derived relative size and the modified base; derived.)
- **Fixed-size flag**: the element ignores size recomputation from its relative size
  when an ancestor is resized or its own min/max/relative size changes. Explicit absolute
  resizes still apply. Scaling still applies.
- **Scale**: effective scale = product of the local scales of the element and all its
  ancestors (a global factor also exists and is always 1). Screen size = trunc(non-scaled
  size × scale). Local scale differs from 1 only during pulsate animations (§2.7) and a
  few HUD effects; min/max sizes do not affect scale.
- Style `Size` children (`ui-style.md` §1.4) set both min and max of the width and/or
  height to the style value when the style is applied (§4.2), which fixes that dimension.
  A fixed-size element is also resized to it immediately. Re-evaluation on resolution
  change updates the style values but not already created components (screens rebuild
  their UI instead).

### 2.3 Anchor, pivot, offsets → screen rectangle

Anchor and pivot each take one of nine values: `TopLeft`, `TopCenter`, `TopRight`,
`CenterLeft`, `Center`, `CenterRight`, `BottomLeft`, `BottomCenter`, `BottomRight`.
When no pivot is given, the pivot equals the anchor.

- **Anchor point**: the point of the parent rectangle named by the anchor: left = x,
  centre = x + w/2, right = x + w (integer division); same for top/centre/bottom.
- **Pivot offset**: computed from the element's scaled size (w, h): left/top 0,
  centre −(w/2) / −(h/2) (integer division of the size, then negated), right/bottom −w / −h.
- **Offsets** (all integers except relative):
  - absolute offset (px);
  - relative offset (fraction of the parent rectangle): trunc(parent w × rx),
    trunc(parent h × ry);
  - both are **mirrored away from the anchor**: the x component is negated when the
    anchor is in the right column (`TopRight`, `CenterRight`, `BottomRight`), the y
    component when the anchor is in the bottom row. Centre column/row: not negated
    (positive moves right/down);
  - screen-space offset (px, never mirrored; used by animations, dragging, the
    accordion popup and clamping helpers).
- **Top-left** = anchor point + pivot offset + mirrored absolute offset + mirrored
  relative offset + screen-space offset. Rectangle = (top-left, scaled size).
- Example: anchor `BottomRight`, pivot `BottomRight`, absolute offset (20, 20) puts the
  element 20 px left of and above the parent's bottom-right corner.

### 2.4 Recalculation and propagation

- The anchor point and pivot offset are cached; the rectangle is rebuilt lazily from
  them. Changes propagate as follows:
  - relative size, min, max, scale basis, explicit resize → own size, anchor point,
    pivot offset, then all descendants with "resize" (each descendant re-derives its size
    from its relative size unless fixed, then its anchor point and pivot offset);
  - absolute, relative or screen-space offset → descendants recompute anchor points
    (no resize);
  - local scale → own and descendants' scale;
  - anchor or pivot alone → only the element's own anchor point or pivot offset; its
    descendants keep their previously computed anchor points until another change
    reaches them (every known caller follows with a propagating change, so Abyssal
    may recompute descendants immediately; **UNVERIFIED** that no visible case
    depends on the stale state);
  - re-parenting to a non-null parent appends the element as the last child and
    recomputes scale, anchor point and pivot of it and its descendants **without**
    re-deriving sizes. Detaching (parent = none) recomputes nothing.
- Size-changed notifications fire whenever an element's absolute or relative size is
  recomputed; text blocks re-wrap and image scales update on them (§10).

### 2.5 Child order

- Children are an ordered list; creation appends. Order defines draw order and update
  order (§5) and layout-group stacking order (§3).
- Operations: move to last; move to first; move to an index (an out-of-range index
  is an error and the element is left detached); sort; reverse; clear (detaches all
  children). Each recomputes the moved element(s) and notifies the parent (layout groups
  and list boxes re-layout).

### 2.6 Resolution change

- The canvas, for each live child: if both relative components are ≥ 1 it sets the
  child's relative size to the canvas relative size (screen width / UI width, 1); if
  only x ≥ 1, sets x; if only y ≥ 1, sets y to 1. Then the canvas is resized to its new
  size with all descendants re-derived, and every text block re-lays out its text.
- Screens additionally rebuild their menus on resolution change (main menu, settings
  menu, remote content). Style `Size` values and fonts are recomputed first
  (`ui-style.md` §1.4, §2.2).

### 2.7 Animation helpers (brief)

- Move over time: absolute offset follows a smoothstep from start to target over a
  duration. Scale over time: non-scaled size follows a smoothstep.
- Slide in/out: screen-space offset interpolated linearly (truncated) from ±amount to 0
  (or 0 to ±amount), after an optional wait; reset to 0 at the end.
- Fade in/out: alpha of the background/hover/disabled colours (text blocks: text and
  hover-text colours) interpolated linearly; optional removal at the end.
- Pulsate: local scale = lerp(start, end, sin(π × t/d)) over d seconds.
- Bounce: after 3 s, screen-space y offset = −trunc(j × 15 × GUI scale) where j rises
  by 4/s to 0.5 and falls back to 0, then stops.
- Flash: see §4.5.

## 3. Layout groups

A layout group stacks its children along one axis (vertical by default). It has no
visuals and is not focusable. Properties: horizontal or vertical; child anchor (default
`TopLeft`); absolute spacing (int, clamped ≥ 0); relative spacing (fraction of the
group's own size along the axis, clamped to [−1, 1]); stretch (default off).

- The layout is recomputed during the group's update when flagged: children added,
  removed or reordered, group resized or rescaled, property changes, a child's "ignored
  by layout groups" flag toggled. Children flagged as ignored are skipped entirely.
- **Placement** (children in order): each child's anchor and pivot are set to the child
  anchor and its screen-space offset is reset to 0. Along the axis, its relative offset
  becomes the running relative position and its absolute offset the running absolute
  position; the cross-axis offsets are kept. Because offsets are mirrored away from the
  anchor (§2.3), a `BottomRight`/`BottomLeft` child anchor stacks upward in a vertical
  group and a right-column anchor stacks leftward in a horizontal group. With a
  centre child anchor the **first** child is centred and the rest follow below/right of
  it (the stack itself is not centred).
- **Advancing**: after each child, the absolute position grows by
  - fixed-size child: its non-scaled size along the axis + absolute spacing (no stretch);
  - otherwise: round(clamp(child size × f, min, max) + absolute spacing × f), where f is
    the stretch factor (1 when not stretching or when the child's scale basis is not
    `Normal`);
  and the relative position grows by relative spacing × F (F = the group's stretch factor,
  not the per-child one), then is snapped to whole pixels:
  round(rel × group size) / group size.
- **Stretch**: before placing, children with a non-`Normal` scale basis get a min size on
  the axis that keeps their aspect (height-based bases fix the width from the height and
  the relative aspect; width-based the reverse; `Smallest`/`Largest` pick by the group's
  shape). Then:
  - min total = Σ (fixed ? non-scaled size : min size) along the axis;
  - total = Σ (fixed ? size : clamp(size, min, max)) + (n − 1) × (absolute spacing +
    relative spacing × group size), n = non-ignored children;
  - F = 1 if total ≤ 0, min total ≥ group size or total = min total; else
    (group size − min total) / (total − min total);
  - every non-fixed child's relative size along the axis becomes
    round(rel × f × group size) / group size (re-deriving its absolute size, clamped).
    This happens in the placement loop **right after that child's advance is
    computed**, so the advance above uses the child's size before stretching (scaled by
    f once, not twice). Confirmed while implementing.
  Stretching is cumulative: a later re-layout starts from the stretched sizes (with a
  factor near 1).
- Cross-axis sizes are never changed by the group.
- The layout runs in the group's update, which comes before its children's update and
  before drawing in the same frame (§5), so a newly built group is laid out before it is
  first drawn.

## 4. Component base

### 4.1 Common properties

Every component has: visible (default true), enabled (true for all concrete types except
layout groups and custom components, where it has no visible effect), focusable (true by
default; false for layout groups and for the internal parts of compound components),
selected flag, state, background colours for normal/hover/selected/pressed/disabled,
outline colour (transparent) and thickness (0), font (default `Font`), tooltip, an
"ignored by layout groups" flag, an "external highlight" flag, a "glow when selected"
flag, user data, and a reference to its style (§4.2).

- Setting "selected" on a component also sets it on all its children (recursively),
  except where a type overrides it (tick box, list box, dropdown, text box).
- The outline drawn by the base component uses the outline thickness, which defaults to
  0, so **style `outlinecolor` alone draws nothing** for frames, buttons and images. Text
  blocks draw their own 1-px outline (§10.3).

### 4.2 Styles applied to components

Component styles come from UIStyle files (`ui-style.md` §1.3). A component is created
with a style name:

- **none** ("null" in XML): no style is applied. Colours stay transparent (images: white,
  §10.2), no sprites.
- **empty**: the style named after the component type (`GUIFrame`, `GUIButton`,
  `GUITextBlock`, `GUIListBox`, `GUITickBox`, `GUIScrollBar`, `GUIDropDown`, `GUITextBox`,
  `GUIImage`, …).
- **a name**: that style. A missing style logs an error and leaves the component
  unstyled.
- **Child styles** for sub-components: looked up in the parent component's style by the
  given name, or by the sub-component's type name when no name is given. If the parent
  has no style, the parent's type-name style is used. A missing child style is silently
  ignored (the sub-component keeps whatever it had).

Applying a style sets: the five background colours, the sprite table (per state), the
outline colour, sprite and colour fade times, colour transition curve, sprite fallback
state, size restrictions (§2.2), and, for text blocks, padding, the six text colours and
the font (when the style names one, or when the block has no font). The current blended
colour is reset to the normal colour.

### 4.3 States and colours

States: `None`, `Hover`, `Pressed`, `Selected`, `HoverSelected`. Each interactive type
sets its own state in its update (§10); passive components keep `None` unless a parent
pushes its state to them (buttons push to their children every frame, list boxes to
their items, images copy their parent's state when drawn).

**Background colour target** for a state: disabled → disabled colour; external
highlight → hover colour; `Hover`/`HoverSelected` → hover; `Pressed` → pressed;
`Selected` → selected, except with "glow when selected" → normal colour; `None` → normal.

### 4.4 Colour and sprite transitions

- Changing state starts two countdown timers: sprite fade = style `spritefadetime`,
  colour fade = style `colorfadetime` (both default 0), and remembers the previous state.
  Timers count down in the component's update.
- **Colour**: each time the component is drawn, the blended colour moves toward the
  target: blended = lerp(blended, target, a) with a = clamp(1 − e(timer)/T, 0, 1), where
  T is the colour fade time and e the transition curve applied to the **raw remaining
  seconds** (not normalised): `Linear` t, `Smooth` t²(3 − 2t), `Smoother`
  t³(t(6t − 15) + 10), `EaseIn` 1 − cos(t·π/2), `EaseOut` sin(t·π/2), `Exponential` t².
  The lerp is per channel on 0–255 values, truncated, and compounds frame after frame
  (frame-rate dependent). With T = 0 the blended colour equals the target at once.
- **Sprite cross-fade** (only when the sprite fade time S > 0): while the timer runs,
  the previous state's sprites are drawn with alpha multiplier clamp(e(timer)/S) and the
  current ones with clamp(1 − e(timer)/S), where e is each sprite's own `transition`
  curve. A previous sprite fades out only if it has `crossfadeout` (default true) or a
  current sprite has `crossfadein`; a current sprite fades in only if it has
  `crossfadein` (default true) or a previous sprite has `crossfadeout`. Without fading,
  current sprites use multiplier A/255 of the blended colour and previous sprites are
  not drawn.
- Previous sprites are drawn with the previous state's (unblended) target colour.

### 4.5 Drawing a component

Order inside one component's draw:

1. If the blended colour has alpha > 0 and the component has **no sprite table at all**
   (unstyled), a filled rectangle in colour × (A/255).
2. If it has a sprite table and blended alpha > 0: sprites for the current state; when
   that state's list is empty, the fallback (`fallbackstate`: a state name, or `Toggle` =
   `Selected` if the component is selected else `None`; default `None`; parsed
   case-insensitively). Previous-state sprites while cross-fading (§4.4). Each sprite is
   drawn over the component rectangle (§9). The current sprites' colour is blended
   colour × multiplier. A styled component with no sprites in the relevant lists draws
   nothing here.
3. "Glow when selected" and state `Selected`: the `UIGlow` style sprite over the
   rectangle in the selected colour.
4. Flash (timer > 0): cycles = max(trunc(duration), 1), cycle length = duration/cycles;
   intensity = sin((timer mod cycle)/cycle × 0.8π); drawn as a filled rectangle or the
   `UIGlow`/`UIGlowCircular` sprite over the rectangle (optionally inflated) in flash
   colour × intensity. Default flash colour `gui.Red`, duration 1.5 s.
5. Outline (if not transparent) with the outline thickness (§4.1).

Type-specific drawing is in §10. Note: the frame type draws its own filled rectangle
first when none of its sprite lists has a sprite, so an **unstyled frame with a colour
fills twice** (alpha compounds: two layers of alpha trunc(A²/255)); a styled frame
without sprites fills once. **UNVERIFIED** on screen; verify with a screenshot of an
unstyled frame with colour alpha 128 over a known background.

### 4.6 Visibility and focus

- An invisible component and its whole subtree are neither updated, drawn nor hit
  tested (they are not put on the update list, §5).
- A non-focusable component has an empty hit area: it never becomes the mouse-on
  component and never shows its tooltip, but its children may.
- Hit area = the rectangle, optionally clamped to the parent's (possibly clamped) hit
  rectangle (list items and all their descendants are clamped to the list's content
  area, §10.7). A clamp to an empty parent gives an empty hit area.
- Disabled components still get hover hit tests (and tooltips) but the interactive
  types ignore clicks and show disabled colours.

## 5. Frame loop: update list, update order, draw order

Per frame (simulation tick on the main menu):

1. The update list is cleared.
2. The selected screen adds its root component(s): adding a component appends it, then
   (unless told otherwise) recursively its visible children in child order with the
   same order key. Invisible components are skipped with their subtree. Some types
   customise this (list boxes add only items inside the view, §10.7; dropdowns add
   their list separately, §10.8).
3. Other systems add theirs (network client, debug console, …), then the screen's own
   logic update runs.
4. GUI update: persistent elements are added (the oldest message box of each type,
   §10.10; the settings or pause menu; open accordion popups with order key 1; context
   menus), then the queued additions are merged into the list: elements with a negative
   order key go first, then order 0 in queue order, then positive ones; within the
   merge each keyed element is inserted after all elements whose key is ≤ its own
   (stable). Duplicates keep their first position. Removals are applied last.
5. The mouse-on component is determined (§6), then every listed component is updated
   in list order.
6. Draw: every listed component is drawn in list order, then text-input previews, the
   screen overlay colour, HUD messages, the **tooltip of the mouse-on component** (§7),
   and finally the cursor.

Consequences: a parent is updated and drawn before its children; later siblings are
drawn on top of earlier ones and get mouse priority; elements added later in the frame
(message boxes, popups, menus) are on top of the screen's UI. Components drawn
"manually" by their parent (list contents, dropdown buttons, progress bar parts) mark
themselves so their list entry does not draw them again.

## 6. Mouse-on rule and cursor

- The **mouse-on component** is chosen once per frame before updates, by scanning the
  update list from the **end** (topmost) to the start for the first focusable component
  whose hit area (§4.6) contains the mouse. (Inventory areas in game can cut the scan
  short; not relevant to menus.)
- **Capture while pressed**: if the primary button is held or was released this frame,
  the previous mouse-on component is kept as is (no scan) — unless there was none, the
  right button is not held and nothing is being dragged; in that case the scan runs, but
  a hit is accepted only if it is the previous component or there was none. So pressing
  on a component keeps it mouse-on until the release frame is over, while pressing on
  empty space and dragging onto a component makes that component mouse-on (and a
  release there counts as a click on it; **UNVERIFIED**, verify by pressing on empty
  background and releasing over a main-menu button).
- "Mouse is on X" = X is the mouse-on component or an ancestor of it.
- A scroll bar being dragged forces itself to be mouse-on every frame (§10.6).
- Button input semantics: *down* = pressed this frame; *held* = currently pressed;
  *clicked* = released this frame after being pressed the previous frame. Clicks fire on
  release.
- **Cursor** (sprites from the style `Cursor`, `ui-style.md` §1.2; drawn last at the
  mouse position, scale GUI scale / 1.5, around the sprite origin). Each component has a
  hover cursor: `Hand` for buttons, tick boxes, list boxes and dropdowns, `IBeam` for
  text boxes, `Hand` or `Default` for scroll bars (§10.6), `Default` otherwise. Choice:
  1. `Waiting` (set by code) overrides everything; while a scroll bar is dragged, its
     bar's hover cursor.
  2. For the mouse-on component c, find its *interaction parent* p: walk up the
     ancestors while each contains the mouse (hit area, or rectangle when the hit area
     is empty); the first **enabled** button, text box, list box or scroll bar is p; the
     walk stops with none at the first ancestor not containing the mouse.
  3. If c is enabled: a list box with no other p → `Default`; else if p is neither a
     button nor a list box, or c is itself a button or tick box → c's hover cursor
     (tick boxes only while in a hover state; nothing for a component covering the whole
     screen).
  4. If p is a list box and c is one of its items: `Hand` when c or an ancestor below
     the list is in `Hover` state.
  5. If p exists and is focusable (and not full-screen) → p's hover cursor.
  6. Otherwise `Default`.
  Because layout groups and custom components count as disabled, they fall through to
  step 5; this is how the inner (focusable) caret layer of a text box yields `IBeam`.

## 7. Tooltips

- Shown for the mouse-on component whenever its tooltip is not empty/whitespace; **no
  delay**, drawn every frame after all components. A per-component callback runs first
  (even without tooltip text).
- Tooltip box: a text block with style `GUIToolTip`, font `SmallFont`, wrapping on,
  created at width trunc(400 × GUI scale); text = the tooltip (XML tooltips are plain
  text, code tooltips may be rich). Its size is set to the measured wrapped text plus
  padding: width = text width + 2 × left padding + right padding, height = text height +
  2 × top padding + bottom padding (the left/top padding counts twice; **UNVERIFIED**,
  measure a tooltip box in a screenshot). The box
  is cached and rebuilt only when the tooltip text changes. Vanilla `GUIToolTip`:
  sliced background, colour white, text colour 228,217,167, padding 8,5,8,5.
- Placement against the target's rectangle: by default the tooltip's top-left corner
  is at the target's bottom-centre point. If the tooltip's right edge then exceeds
  screen width − 10, its top-right corner is put at the target's bottom-left point. If
  its bottom then exceeds screen height − 10, it is moved above: its bottom corner (same
  side as before) at the target's top-centre or top-left point. No other clamping
  (it may leave the screen on the left/top). Pivot offsets use the box's size (§2.3).
- A second form places a tooltip at a point (used by some HUD code): padding of
  trunc(10 × GUI scale) is added instead, and it is shifted left/up by its own size if
  it overflows the right/bottom margin of 10 px.
- Tooltips are suppressed while tutorial video content is running.

## 8. Clipping

Clipping uses the scissor rectangle; each clipping element intersects the current
scissor with its area, draws, and restores the previous scissor:

- list box: its content area, for drawing the items (when "hide children outside frame",
  default on, and the list has items);
- text block with overflow clip active: the inner area (rectangle minus left/right
  padding, full height); if that area does not intersect the current scissor at all the
  text **and the text block's outline** are skipped;
- image with `ScaleToFitLargestExtent` or a custom blend state: its rectangle;
- custom component with "hide elements outside frame"; progress bar: the filled area.

There is no general clipping of children to their parent: children may draw outside
the parent's rectangle.

## 9. Sprites in UI

### 9.1 Sprite element (shared attributes)

Used by style `<Sprite>` children and by `<Image>`/`<GUIImage>` XML elements.

| Attribute / child | Meaning |
|---|---|
| `texture` | image path (content path, `%ModDir%`); missing → error, sprite has no texture |
| `sourcerect` | x, y, w, h in texture pixels; w or h of 0 → texture width/height; missing → whole texture |
| `sheetindex` + `sheetelementsize` | alternative source rect: (ix × w, iy × h, w, h) |
| `size` | multiplier of the source size (default 1,1); the sprite's nominal size = size × source size. Used as the draw origin for aspect-kept sprites and images (half of it) |
| `origin` | relative origin (default 0.5,0.5); not used by UI sprite drawing except cursors |
| `compress` | allow texture compression (default true, `settings.md`) |
| `<override language="…">` | per-language `texture` and/or `sourcerect` (first child whose language equals the current language) |

- A sprite without a texture (missing attribute or file) is drawn as a **1-px magenta
  outline** over the target rectangle, after an error.

### 9.2 UI sprite attributes (style sprites)

| Attribute | Default | Meaning |
|---|---|---|
| `state` | (all states) | see `ui-style.md` §1.3 |
| `slice` | none | four absolute **texture** coordinates x1, y1, x2, y2 of the stretchable centre (not relative to the source rect) |
| `tile` | **true** | non-sliced sprites are tiled at native pixel size, not stretched |
| `maintainaspectratio` | false | non-sliced, non-tiled: scale uniformly to fit, centred |
| `maintainborderaspectratio` | false | sliced: borders scale with the uniform fit factor (below) |
| `minborderscale` | 0.1 | lower bound of the border scale; **also used as the upper bound** when present (default upper bound 10), so `minborderscale="1"` pins borders at 1 |
| `crossfadein`, `crossfadeout` | true | §4.4 |
| `transition` | `Linear` | per-sprite fade curve (case-insensitive) |

### 9.3 Non-sliced drawing

- Tiled (default): the source rect is repeated at scale 1 from the rectangle's top-left
  corner, rows and columns, the last row/column cut to fit (partial source width/height,
  truncated). A UV offset (only from code) shifts the pattern.
- Not tiled, aspect kept: scale = min(w / source w, h / source h); the sprite is drawn
  centred on the rectangle centre with origin = half the nominal size (so a `size` other
  than 1 shifts it; derived).
- Not tiled, not kept: stretched to the rectangle (sprite effects such as flips apply).

### 9.4 Nine-slice

- Slices: the source rect is cut by the slice rectangle into 3×3 parts: corner widths
  are (slice x1 − source x) and (source right − slice x2); heights likewise.
- Border scale s (unless `maintainborderaspectratio`): the minimum of
  clamp(rect **width** / (top-left height + bottom-left height), 0, 1),
  clamp(rect **height** / (top-left width + top-right width), 0, 1) and the sliced-sprite
  scale (`ui-style.md` §3: 1 within ±0.1 of GUI scale 1, else GUI scale), then clamped
  to [min, max border scale]. Note the axes are crossed (width against border heights);
  reproduce as is.
- With `maintainborderaspectratio`: s = 1 and a = min(w / source w, h / source h) scales
  the **widths only** (left/right columns); heights use s = 1.
- Centre height = h − trunc((top + bottom border heights) × s); centre width = w −
  trunc((left + right widths) × s × a). Column widths: left/right = trunc(width × s × a),
  middle = centre width; row heights: top/bottom = trunc(height × s), middle = centre
  height. Parts are drawn left to right, top to bottom, each stretched into its cell
  starting at the rectangle's top-left; a column or row with size ≤ 0 is skipped (the
  following parts move up/left). Sprite flips and UV offsets are ignored for sliced
  sprites.

### 9.5 Colour

The draw colour multiplies the texture per channel, alpha included, and the result is
blended non-premultiplied (§1). Components pass "colour × (A/255)" in most places
(images, text, filled rectangles), i.e. the alpha is applied twice in alpha (§1).
Style sprites of the base component use blended colour × multiplier (§4.5).

## 10. Component types

### 10.1 Frame

A plain rectangle with optional style (default style `GUIFrame`: sliced
`UIAtlasFrames.png` frame, colour 255,255,255,242). Enabled; focusable by default (so a
frame under the mouse blocks components below it from becoming mouse-on). Drawing: §4.5
plus the extra fill noted there.

### 10.2 Image

- Shows either a style's sprites or a given sprite. Unstyled images have all five
  background colours white.
- Scaling mode (`scaletofit`): `None` (scale 1), `ScaleToFitSmallestExtent` (scale =
  min(w / source w, h / source h); whole image visible), `ScaleToFitLargestExtent`
  (scale = max(…); image covers the rectangle, clipped to it, §8). Scale is recomputed
  when the rectangle is resized; a zero-size source gives scale 1.
- Given sprite: drawn centred on the rectangle centre (float, not truncated), origin =
  half the sprite's nominal size, at the scale, with rotation if any, colour =
  state colour × (A/255). Optional crop: the source is reduced to at most
  (w / scale, h / scale), centred in the source, origin = half of it.
- Style sprites: the sprites of the image's current state only (**no fallback**, no
  fade, no glow, no flash, no outline), each drawn as in §9 over the rectangle in state
  colour × (A/255); with a rotation, drawn rotated about the centre and scaled to fit
  instead.
- The image's state is copied from its parent every draw (or a fixed override state).
- Lazily loaded textures (some code paths) are loaded on first draw, optionally in the
  background (drawn only when ready).

### 10.3 Text block

Background as §4.5, then text, then an outline.

- Inputs: text (plain or rich), font, text alignment (default `TopLeft` from code;
  XML defaults in §11.5), wrap, padding (left, top, right, bottom; from style), text
  scale (default 1), auto-scale horizontal/vertical, overflow clip, upper-case mode
  (inherit/yes/no, `ui-style.md` §4.2), censor (each character drawn as U+2022), text
  colours per state, optional shadow and text outline colour, optional strikethrough,
  "round to whole pixels" (default on).
- Alignment values (flags): `Left`, `CenterX`, `Right`, `Top`, `CenterY`, `Bottom` and
  combinations `TopLeft`, `TopCenter`, `TopRight`, `CenterLeft`, `Center`,
  `CenterRight`, `BottomLeft`, `BottomCenter`, `BottomRight`, `Any`.
- **Layout** (on text, size, font, scale, padding or alignment change):
  - wrapping (only when wrap is on and the width > 0): to width (w − pad L − pad R)
    divided by text scale (`ui-style.md` §4.1); text size = measured wrapped text
    (empty text measures as one space);
  - without wrap, overflow clip becomes active when the text width exceeds w − pad L −
    pad R;
  - auto-scale: limits are (max(w − pad L − pad R, 5), max(h − pad T − pad B, 5)); the
    width limit applies only with horizontal auto-scale, the height limit only with
    wrap or vertical auto-scale. If the text size × scale exceeds a limit and the scale
    is above 0.1, scale := max(0.1, min(limit ratios)) − 0.01 and the layout is redone
    (repeats until it fits or the scale is ≤ 0.1). A text change resets the scale to 1
    when auto-scaling;
  - position: x = pad L for `Left`, w − pad R for `Right`, otherwise the inner centre;
    y = pad T for `Top` (origin at the text top), h − pad B for `Bottom` (origin at the
    text bottom), otherwise inner centre (origin at half the text height); origin and
    position truncated to whole pixels. Horizontal centring/right alignment is then done
    per line by the font (`ui-style.md` §2.5).
  - an alignment with no horizontal flag (e.g. value 0 from a failed XML parse) starts
    the text at the inner centre (derived).
- If created with height 0 and non-empty text, the block's height is set to the
  measured (wrapped) text height (vertical padding not added).
- **Drawing**: draw position = rectangle top-left + text position + text offset
  (truncated); text colour: disabled → disabled text colour, else by state (`Hover` →
  hover, `Pressed` → pressed, `Selected` → selected, `HoverSelected` → hover-selected,
  `None` → normal). Hover and pressed text colours default to the normal one;
  hover-selected defaults to hover. Drawn colour = colour × (A/255). Text outline (if
  set) then shadow (`ui-style.md` §2.5) are drawn beneath. Rich text colour ranges get
  the text colour's alpha (`ui-style.md` §4.3). Strikethrough: a line of thickness 2 at
  half the line height through each line, text colour unless given.
- After the text, if outline colour alpha × current background alpha > 0: a 1-px outline
  in outline colour × (background A/255).
- Clickable rich-text ranges: when the mouse is over a character inside a range the
  cursor becomes `Hand` and clicks invoke the range's action.

### 10.4 Button

- Structure: the button (focusable, cursor `Hand`) with two children filling it: a
  frame (not focusable) that shows the button style, and a text block (not focusable,
  anchored `Center`, default alignment `Center`) styled by the button style's child
  `GUITextBlock`. A style without that child (e.g. `ListBoxElement`) is assumed to
  give the label the default `GUITextBlock` style (UNVERIFIED: screenshot the
  original's gender buttons on the New Game crew page). The button itself draws only an optional pulse glow and its outline;
  the visuals come from the frame and text. Default style `GUIButton` (vanilla: sliced
  sprites per state, text colour 16,34,33, padding 10,0,10,0, `SubHeadingFont`,
  height 30/35/37/40/45 px at the breakpoints, then 3.4vh).
- If created with height 0 and a label, its height becomes the label's measured height
  and that becomes the min height.
- **State each update**: if the mouse is inside the rectangle, the button is selectable,
  focusable, enabled and the mouse is on it (§6):
  - state = `HoverSelected` if selected, else `Hover`;
  - primary pressed this frame → "button down" callback;
  - primary held → state `Pressed` (with a "pressed" callback, only if it returns true);
    hold-to-confirm buttons accumulate hold time;
  - else primary clicked (released) → if hold-to-confirm is off or the hold time
    exceeded its duration (default 5 s): play its click sound (§12) and call the click
    callback; a true result sets state `Selected` for this frame only; without a
    callback the selected flag toggles;
  - otherwise the hold time resets.
  Else: hold time resets; state = `Hover` with external highlight, else `Selected` if
  selected, else `None`.
- Every update the button copies its state to all its direct children (frame, label,
  any added children).
- Enabling/disabling propagates to the frame and label. Colour setters propagate to the
  frame.
- Hold-to-confirm shows an overlay bar (yellow, then red/green × 0.33) growing with the
  hold time. Pulse: every 2 s a white flash on the frame and an expanding
  `EndRoundButtonPulse` glow (used in game, not in menus).

### 10.5 Tick box and radio buttons

- Structure: an unstyled container (focusable, cursor `Hand`) holding a horizontal
  layout group with a square box frame (height-based scale basis, fixed size) and a
  label text block (alignment `CenterLeft`, styled by the tick box style's child
  `GUITextBlock`). The box gets the style `GUITickBox` (or the given one, e.g.
  `GUIRadioButton`) after a fallback of dark grey colours. If the style fixes a height,
  the container's min and max size become the box's and the container is resized to
  that height. The box is resized to the container height (square); the label width =
  container width − box width.
- Content width = box width + label pad L + label text width + label pad R. Only the
  part of the container left of x + content width reacts to the mouse.
- **State**: if the container is the mouse-on component, enabled and the mouse x is
  inside the content width: `HoverSelected`/`Hover`; while the primary button is held,
  `Selected`; on click: toggle (radio buttons: select only), then play the tick sound.
  Otherwise `Selected` if selected else `None`. State changes are pushed to the box and
  the label.
- Changing the selected flag sets the state and calls the selection callback (unless
  suppressed). In a radio group, the currently selected button cannot be deselected;
  selecting one deselects the others (the group's change callback runs on every
  selection request, even a repeated one).
- Vanilla `GUITickBox`/`GUIRadioButton`: sprites for all five states (the `Pressed`
  sprite is never shown by this logic; **UNVERIFIED**, screenshot a tick box while the
  button is held), label text colour 228,217,167, hover
  text white / 244,240,220.

### 10.6 Scroll bar and slider

- Structure: the scroll bar (focusable) with a track frame and a bar (a button, not
  styled by itself). Orientation: as requested, else horizontal when wider than tall.
  The track gets the style's child `GUIFrameHorizontal`/`GUIFrameVertical`, the bar
  `GUIButtonHorizontal`/`GUIButtonVertical` (default style `GUIScrollBar`; sliders use
  `GUISlider`, whose bar has a fixed size from its `Size` children and two stacked
  sprites). Hover cursor: `Default` for the default style, `Hand` otherwise.
- Padding = the track style's padding. Bar size (0–1) gives the bar's length:
  trunc((track inner length) × bar size) along the axis, full inner width across (both
  clamped by the bar's own min/max, so slider knobs keep their size).
- Scroll value s ∈ [min, max] (default 0–1). If a step is set the reported value is
  round(s / step) × step (half to even); the stored value is unrounded. Bar position =
  pad + trunc(rounded value × (track length − bar length − pad start − pad end)),
  clamped to [pad start, track length − bar length − pad end], as the bar's absolute
  offset (bar anchored `CenterLeft`/`TopCenter`). Mapping to a value range: see
  `settings.md` §6.1.
- **Dragging**: pressing the primary button on the bar (press frame) starts dragging
  if the bar size < 1, plays `Select`, and shows the bar's `Pressed` state. While
  dragging, the scroll bar is forced mouse-on; each frame, if the mouse is strictly
  inside the scroll bar's extent along its axis, the value moves by mouse delta /
  (track length − bar length − paddings); a move callback runs when the delta is
  non-zero. Releasing ends the drag and calls the release callback.
- **Clicking the track** (release while the track is mouse-on): the bar jumps one bar
  length toward the mouse (scaled by unclamped/clamped bar size for long lists), then the
  release callback runs.
- Track state: `Hover` when mouse-on, `Pressed` while held over it.
- Boolean switch mode (some toggles): snaps toward the nearer end by 0.1 per frame; a
  short click flips it.
- Disabled: no update at all; the bar is deselected.

### 10.7 List box

- Structure: the list box (focusable, cursor `Hand`) with a content background frame
  (filling it; styled with the list style and then the list style's child `GUIFrame`;
  not focusable; hit area clamped), an inner content frame (unstyled, never drawn itself;
  items are its children) and a scroll bar. Items must be added to the content frame.
  Padding = the list style's padding (vanilla 5,5,5,5).
- Scroll bar thickness = trunc(min((25 + 25 × GUI scale)/2, h/3)) (h/3 integer
  division). A vertical list puts it at the right edge inset by pad R (anchor
  `CenterRight`), height h − pad T − pad B; horizontal at the bottom inset by pad B. (A
  flag places it on the other side.)
- Content area = list size minus the bar thickness across the axis (only when the bar
  is visible — or enabled, with "keep space for scroll bar"), minus padding, placed at
  (pad L, pad T).
- **Items**: placed in child order along the axis from offset −trunc((total − content
  length) × scroll) (0 when everything fits), each at the running position, advancing by
  item length + spacing (default spacing 0). Invisible items are skipped. Positions are
  set as absolute offsets each update. Grid mode wraps items into rows/columns.
- Total = Σ visible item lengths + (number of visible items) × spacing (spacing counted
  once per item, including the last); optional bottom padding adds (list height − last
  item height).
- Bar size: unclamped = min(content length / total, 1); bar size = max(unclamped,
  20 / content length). The scroll bar is enabled only when bar size < 1 and is hidden
  when disabled (auto-hide, default on); hiding it widens the content area.
- **Mouse wheel** (when the mouse is on the list or inside it, or on its bar; the
  innermost scrollable list wins): scroll −= wheel delta / 500 × unclamped bar size
  (wheel delta is 120 per notch with standard mice). Smooth-scroll lists can instead
  step one item.
- **Item state** each update: an item that is focusable, inside its rectangle and the
  mouse is on it → `Hover` (also when selected); else selected items → `Selected`;
  else `None` (`Hover` with external highlight). Clicking (release; some lists use press)
  a hovered item selects it.
- **Selection** (modes: single, multiple, shift/ctrl multiple, none): the selection
  callback may refuse; single mode replaces the selection; multiple toggles; with
  shift, a range. Selecting from code scrolls so the item is visible. Clicking takes
  keyboard focus (arrow keys then move the selection: up/down for vertical lists,
  left/right for horizontal; any other key releases focus). A `Select` sound plays on
  click when the list has "play sound on select" (off by default) and the item does not
  play its own.
- **Update list and drawing**: the list adds itself, then only the items that intersect
  the content area (stopping at the first item outside after one inside), then its
  scroll bar if enabled. It draws the content background, then the items (and their
  descendants) clipped to the content area (§8), skipping items outside, then the scroll
  bar if visible. "Inside" means the item's rectangle overlaps the content area on the
  axis, edges inclusive.
- Item hit areas (and all their descendants', except nested lists) are clamped to the
  content area.
- Dragging items to reorder exists (several modes); not used by the main or settings
  menu beyond the content package list.

### 10.8 Dropdown

- Structure: the dropdown (focusable, cursor `Hand`, own style default `GUIDropDown`)
  containing a button with style `GUIDropDown` (label overflow-clipped, alignment
  default `CenterLeft`) and a list box (unstyled, then styled with the dropdown style's
  child `GUIListBox` on both the list and its background). If the button style has a
  child `DropDownIcon`, an icon image (60 % of the button height, square, anchored
  `CenterRight`, 5 px from the edge) is added and the label's right padding grows by
  the icon width.
- List size: (trunc(dropdown width × list scale), dropdown height × clamp(element count,
  2, 10)), default 4 elements; below the dropdown (anchor `BottomCenter`, pivot
  `TopCenter`) or above it. Items are text blocks (or tick boxes in multi-select) of
  size (content width, button height) with style `ListBoxElement`.
- Clicking the button toggles "dropped" (once per frame) and, when opening, takes
  keyboard focus. While dropped, the list is added to the update list with order key 1,
  hooked to the highest styled ancestor below the screen frame, so it is drawn on top
  and gets mouse priority.
- Selecting an item sets the button label to the item's text, closes the list and calls
  the callbacks (the list plays `Select`). A click released outside both the list and
  the button closes it. Up/Down keys move the selection while focused.
- The dropdown draws its own style under the button (the button's frame also draws the
  same style on top; **UNVERIFIED**, compare a closed dropdown screenshot with a
  single-draw rendering). Disabling the dropdown disables its list, not its
  button.

### 10.9 Text box

Visual and layout rules only; editing behaviour is summarised.

- Structure: the text box (focusable, cursor `IBeam`, own colour forced to white after
  its style is applied), a frame (style `GUITextBox` or the given style), a text block
  inside the frame (alignment default `Left`, styled by the style's child
  `GUITextBlock`), a caret/selection layer, an optional clear button and an optional pen
  icon (style child `TextBoxIcon`, 60 % height, right side); the icon reduces the text
  block's max width. Vanilla height from `Size`: 30 px at 1080p.
- State: `Hover` when the mouse is over it (and not over a button), `Selected` while it
  has keyboard focus, else `None`; the text block copies the state. The frame's state is
  never changed (stays `None`), and the text box itself also draws its style's sprites
  in its own state underneath the frame (**UNVERIFIED**; verify with screenshots of a
  normal, hovered and focused text box).
- Focus: pressing inside selects it (caret placed at the nearest character; plays
  `Select` when it was not focused), a click outside deselects. Enter calls the submit
  callback.
- Caret: a 1-px line from y + 3 to y + line height × scale − 3, 2 px right of the caret
  position, blinking (visible the first 500 ms of each second), text colour × (A/255).
  Selection: rectangles of white × 0.25 per line, at least trunc(5 × GUI scale) wide.
- Overflow: with a max length the label is overflow-clipped and the text is shifted so
  the caret stays inside the padded area. Without wrap and with "clamp text", input
  that would not fit is cut.
- Editing keys: characters, backspace (ctrl: clear all), delete, left/right/up/down,
  ctrl+A/C/V/X/Z/R, double-click selects all. IME composition text is drawn on top of
  everything after the component pass (§5).

### 10.10 Message box

- A full-screen dimming frame (relative size of the canvas, anchored `Center`) with
  style `GUIMessageBox.<Type>` if it exists, else `GUIMessageBox`; types `Default`,
  `InGame`, `Vote`, `Hint`, `Tutorial`, `Warning`. Vanilla `Default`/`Warning`: colour
  0,0,0,204 with a sliced inner-shadow sprite. An inner frame (style child `GUIFrame`)
  holds the content.
- Width = max(400, trunc(400 × screen width / 1920)) × (1.0 `Default`, 1.25 `Hint`, 1.5
  others), or screen size × the given relative size; at least the given min width.
- **Default/Vote/Warning layout**: inner frame anchored `Center` (`Vote`: `TopRight`,
  offset (−trunc(64 × GUI scale), +same)). Inside, a vertical layout group (90 % × 85 %,
  centred, absolute spacing 5) with: a header text block (`SubHeadingFont`, centred,
  wrapped, height from text, used as min height); an optional body text block (wrapped,
  alignment default `TopLeft`, fixed to its measured size); a button column (layout
  group, 100 % wide, anchored `BottomCenter`, ignored by the parent layout, child anchor
  `TopCenter`, spacing 5, fixed height (button height + 5) × button count, where button
  height = the `GUIButton` style height or 35). Buttons are 60 % of the column width
  and 1/n of its height (clamped by the style height); if any label is wider than its
  button, all become 95 % wide; all labels are then scaled to the smallest common
  auto-fit scale.
- Height when not given: h = header + 5 + body (or 0) + 5 + button column + 20, at
  least the min height; inner frame height = max(h / 0.85, h + trunc(50 × y scale));
  content height = h.
- The simple form (header + text) has one button labelled with the literal text `OK`
  (not localised) that closes the box; Enter presses it.
- Only the **first** open message box of each type in the open list (normally the
  oldest; loading boxes are put first) is shown and updated, types in the order above,
  so `Warning` is on top; if the newest box is a "draw on top" box it is added last. Closing
  removes it immediately (animated types slide out first).
- `InGame`/`Tutorial`/`Hint`: animated slide-in boxes used in game (not needed for the
  menus); `InGame` auto-closes after 15 s when not hovered.

### 10.11 Custom component, progress bar

- Custom component: unstyled, draws/updates through callbacks, optional clipping to
  its rectangle.
- Progress bar: a frame (style child `GUIFrame`) and a fill frame (style child
  `Slider`) clipped to the fill area: the padded inner area minus the fill sprite's
  first-slice border sizes (× border scale), filled to round(length × value) (at least
  1 px), from the left (horizontal) or the bottom (vertical); fill colour = the bar's
  state colour. After drawing, the sprite batch is restarted with the **default
  sampler** (clamped linear) instead of the GUI sampler (**UNVERIFIED** visual effect:
  tiled sprites drawn after a progress bar in the same batch would clamp instead of
  wrap; check the settings menu audio tab).

## 11. XML layouts

### 11.1 Entry points

- Main menu remote content: a document whose root's children are each loaded into a
  full-screen, non-focusable, unstyled container frame of the main menu. In release
  builds the local `Content/UI/MenuContent.xml` is **not** read; the document is fetched
  from the remote menu-content URL in the player config (`MenuContent.xml` appended),
  leading junk before the first `<` is dropped, and it is reloaded on resolution
  change. Any exception while loading aborts the rest of the document (components
  already created stay) and is only reported to analytics.
- Open question for Abyssal (user decision): the original fetches this document from
  the network and caches remote images in `Downloads/` under the working directory
  (the install). Abyssal must not write into the install (AGENTS.md §5), so whether to
  fetch remote content at all, and where to cache images, has to be decided.
- Credits (`Content/Texts/Credits.xml`): root attributes `scrollspeed` (default 100) and
  `spacing` (int, default 0); each child is loaded into an unstyled list box's content;
  all top-level items are made non-focusable.

### 11.2 Conditionals

Before anything else, every direct child named `Conditional` (case-insensitive) is
checked; if any fails, the element (and its subtree) is skipped. A `Conditional` element
loaded on its own produces nothing. Its attributes are evaluated in document order
(names case-insensitive, unknown names ignored); some decide immediately:

| Attribute | Rule |
|---|---|
| `language` | comma list; fails unless the current language is in it |
| `gameversion` / `mingameversion` / `maxgameversion` | game version equal / ≥ / ≤ (an unparseable version throws, aborting the load) |
| `identifierdismissed` | fails if that identifier is in the dismissed-notifications list (`DismissedNotifications`, `settings.md` §5) |
| `buildconfiguration` | `debug`, `unstable`, `release` (case-insensitive): **passes immediately** (remaining attributes not checked) if it matches the build, otherwise fails |
| `mingamelaunches` | **decides immediately**: passes if the game-launch statistic is **greater** than N; unparseable → fails |
| `appsubscribed` / `appnotsubscribed` | **decides immediately**: (not) subscribed to the Steam app id; fails without Steam or with an unparseable id |

So in `identifierdismissed="x" mingamelaunches="20" buildconfiguration="release"` the
build is never checked. Abyssal's build counts as `release`.

### 11.3 Element names

Matched case-insensitively (any other name throws "not implemented", aborting the load,
§11.1):

| Names | Creates |
|---|---|
| `Text`, `GUITextBlock` | text block (§11.5) |
| `Link` | button that opens a URL |
| `Frame`, `GUIFrame`, `Spacing` | frame (`Spacing` defaults to no style) |
| `Button`, `GUIButton` | button |
| `ListBox`, `GUIListBox` | list box (children go into its content) |
| `LayoutGroup`, `GUILayoutGroup` | layout group |
| `Image`, `GUIImage` | image |
| `Accordion` | button with hidden content (§11.7) |
| `GridText` | rows of three text blocks (§11.8); returns nothing |
| `Conditional` | nothing |

Children of a created component are loaded recursively into it (list boxes: into
their content), skipping `Conditional` children.

### 11.4 Rect attributes (all elements)

- `anchor`, `pivot`: one of the nine values, parsed **case-sensitively** (exact member
  name or a number); default anchor `TopLeft`, default pivot = the anchor. An
  unparseable anchor gives `TopLeft` (and the default pivot then follows `TopLeft`);
  an unparseable pivot gives `TopLeft`.
- `absolutesize` (exact lowercase attribute name required): absolute size in px; else
  `relativesize` (default 1,1).
- `minsize`, `maxsize` (exact lowercase names): points; for absolute-size elements they
  are stored without reclamping the current size (take effect at the next
  recalculation).
- `scalebasis`: `Normal`, `BothWidth`, `BothHeight`, `Smallest`, `Largest`
  (case-insensitive; unparseable → `Normal`).
- `relativeoffset`, `absoluteoffset`.
- Points and vectors follow `xml-reading.md` §4.4 (a malformed value becomes zero, so a
  malformed `maxsize` yields a zero max size).

### 11.5 Per-element attributes

- **Style**: `style` attribute; missing → the type default (§4.2); the literal `null` →
  no style. Layout groups ignore `style`. `Spacing` frames default to no style.
- **Text** (text blocks, buttons, links, accordions, grid text): the `text` attribute
  (exact lowercase name) if present, else the element's inner text (all descendant text
  nodes concatenated, including leading/trailing newlines and indentation). The
  two-character sequence `\n` becomes a newline. Texts are **literal, not localised**:
  no text keys are looked up. Text blocks and button labels are parsed as rich text
  (`texts.md` §4); tooltips are plain.
- **Text block**: `color` (exact name) = **text colour** for all states (not the
  background); `scale` = text scale (default 1); `wrap` (default **true**); `alignment`
  (helper enum parsing, case-insensitive) default `Left` if the text contains a
  newline, else `Center`; `font` = a font slot name exactly as in `ui-style.md` §1.2
  (case-insensitive, **the `Font` suffix is required**, e.g. `smallfont`; unknown names
  such as `VideoTitleFont` fall back to `Font`). After creation (height from text when 0,
  §10.3) the block is made **fixed size** at its current size.
- **Button / Link / Accordion**: `textalignment` (case-sensitive; default `Center`;
  unparseable → no flags, §10.3); `identifier`: clicking adds it to the dismissed
  notifications. `Link` also `url`: clicking opens it (Steam overlay browser when Steam
  runs, else the system shell); errors are logged.
- **List box**: `ishorizontal`, else not `isvertical` (default vertical).
- **Layout group**: `ishorizontal`/`isvertical` as above; `childanchor` (case-sensitive,
  default `TopLeft`, unparseable → `TopLeft`); `stretch`; `relativespacing`;
  `absolutespacing`.
- **Image**: the element itself is the sprite element (§9.1: `texture`, `sourcerect`, …);
  `scaletofit` (default `ScaleToFitSmallestExtent`). With `url`: the file is downloaded
  once into `Downloads/` under the working directory (file name derived from the URL with
  `/`, `:`, `http(s)` and dots removed, plus the extension) and used as the texture;
  connection errors or non-OK responses skip the element.
- **All created components** (after children): `tooltip` (plain text);
  `autoscalevertical`, `autoscalehorizontal` (text blocks and button labels; only turn
  on).

### 11.6 Resize to fit children

With `resizetofitchildren="true"` (after the children are loaded, before any layout
update), the component is resized and then multiplied by `relativeresizescale`
(default 1,1; truncated):

- layout group, horizontal: width = Σ child widths; vertical: min height and height =
  Σ child heights (width unchanged). All direct children count, including hidden ones
  and those ignored by the layout (e.g. accordion content). Then, if it has children, + (n − 1) × (absolute
  spacing + group length × relative spacing) along the axis (truncated, using the size
  after the first step);
- list box: width = Σ (child width + spacing) for horizontal; for vertical, min height
  and height = Σ (child height + spacing), where the "children" are the list box's own
  parts (content background and scroll bar), **not** its items (derived quirk; vanilla
  content does not use this);
- any other component: (max child right − min child x, max child bottom − min child y)
  from the children's current rectangles (no children → exception, aborting the load).
- Setting the size re-derives the relative size and resizes non-fixed descendants
  proportionally (§2.4); the scale step cannot shrink below a min height set above.

### 11.7 Accordion

- A button (as §11.5) whose child elements are loaded into the **button's parent**
  (not the button), hidden, ignored by layout groups, remembering their anchor and
  pivot. `tooltip`/resize attributes are not processed for accordions.
- `openontop="false"` (default): a click toggles the content's visibility (and its
  layout-group participation) and re-lays out the parent group.
- `openontop="true"`: a click detaches each content element from its parent (it keeps
  its size), positions it on screen so that its remembered pivot sits at the remembered
  anchor point **of the button's rectangle**, makes it visible and registers it as the
  single open popup (another popup closes). Open popups are added to the update list
  with order key 1 each frame (on top of the menu). **Any primary-button press closes
  all popups** (they still receive that frame's update), including presses inside the
  popup (e.g. on its scroll bar) and on the accordion button itself, whose release then
  reopens it (**UNVERIFIED**; with a fixture menu, click outside, inside the popup and
  on the button of an open accordion).

### 11.8 Grid text

The text is split on commas into cells, three per row: column 1 starts a row container
(a text block anchored `TopCenter`, width trunc(0.7 × parent width), text left-aligned
by its `CenterLeft` placement), columns 2 and 3 are text blocks inside it anchored
`Center` (alignment `Center`) and `CenterRight` (alignment `CenterRight`). Other
attributes as for text blocks.

### 11.9 Errors (summary)

- Unknown element, malformed version in a conditional, resize-to-fit without children:
  exception; the remaining XML is not loaded, created components stay.
- Missing style, missing texture: error logged, component shown unstyled / magenta
  outline (§9.1).
- Abyssal reports these through its error channel instead of analytics; whether to keep
  the "partial tree stays" behaviour is a parity question (keep it).

## 12. UI sounds

Sounds are `<guisound file="…" guisoundtype="…"/>` prefabs (sounds content); playing a
type picks one of its prefabs at random (unsynced RNG) and plays it in the `ui` sound
category. Types: `UIMessage`, `ChatMessage`, `RadioMessage`, `DeadMessage`, `Select`,
`PickItem`, `PickItemFail`, `DropItem`, `PopupMenu`, `Decrease`, `Increase`, `UISwitch`
(three variants in vanilla), `TickBox`, `ConfirmTransaction`, `Cart`.

Triggered by the components in this spec:

| When | Type |
|---|---|
| Button clicked (release over it), if the button plays sounds (default yes); per-button type, default `Select` | `Select` |
| Tick box / radio button clicked (also when an already selected radio is clicked); per-box type | `TickBox` |
| Scroll bar / slider drag starts | `Select` |
| List item clicked or chosen by arrow keys, only for lists that play sounds (dropdown lists do) | `Select` |
| Text box gains focus by click | `Select` |
| List drag start/stop (when configured) | configured |
| HUD message added | `UIMessage` (or given) |

Menu screens may assign other types to particular buttons (see `main-menu.md`,
`settings-menu.md`).

## 13. Test plan

Unit tests (hand-written fixtures, no install files):

- Rect maths: all 9 anchors × 9 pivots on a parent (10, 20, 301, 201) with odd sizes;
  mirrored absolute and relative offsets (right column/bottom row negated, centre not);
  relative offset truncation; pivot halves of odd sizes; min/max clamping with min >
  max; every scale basis on a 300×100 parent; absolute size → relative size →
  re-derived after a parent resize; fixed-size children unchanged by parent resize;
  re-parenting keeps the size.
- Canvas/ultrawide: 2560×1080 (UI width 1920): canvas rect = 2560 wide; a canvas child
  with relative (0.5, 1) anchored `Center` is 960 wide at x 800; a parentless element
  anchored `TopRight` ends at x 1920. Resolution change resizes children with relative
  components ≥ 1.
- Layout group: vertical/horizontal, each child anchor, absolute and relative spacing
  with pixel snapping, ignored children, fixed-size children, stretch factor formula
  (including min-size and `BothHeight` children), round-half-even cases.
- States: button state machine over a scripted input sequence (hover, press, hold,
  release inside/outside, press outside then release inside, disabled, selected,
  external highlight); tick box content-width hit area and radio group rules; list item
  states.
- Mouse-on: overlapping components, non-focusable ones, capture while held, order keys
  (negative / 0 / positive) in the update list.
- Colour fade: per-frame compounding lerp with each curve for T = 0.5 and 1, truncation.
- Colour × factor: alpha-only, trunc(A²/255) for 0, 128, 204, 242, 255.
- Nine-slice cell sizes for the vanilla-shaped `GUIButton`, `GUITickBox`
  (`minborderscale="1"` pins), `MainMenuNotificationButton`
  (`maintainborderaspectratio`, zero-height top/bottom rows) at GUI scales 0.667, 1.0,
  1.333, 2.0; crossed-axis border scale for a 20 px tall, 300 px wide target.
- Tiling: partial last row/column sizes; aspect-kept placement.
- Text block: alignment flags incl. 0; padding; auto-scale loop (−0.01 steps, 0.1
  floor); height from text; overflow clip activation.
- Tooltip size (double left/top padding) and the three placements near screen edges.
- List box: scroll bar thickness, content area with/without bar, item offsets, total
  with spacing counted n times, bar size floor 20 px, wheel delta 120.
- Message box default layout heights for 1–3 buttons at 1920×1080 and 1280×720.
- XML loader on a hand-written menu: element names in mixed case, `style="null"`,
  `Spacing`, inner text vs `text`, `\n`, `color` as text colour, wrap/alignment
  defaults, `font="smallfont"` vs `font="small"`, anchor case-sensitivity, conditionals
  (each attribute; short-circuit of `mingamelaunches`/`buildconfiguration`; failing
  child skips parent), unknown element aborts the rest but keeps earlier siblings,
  `resizetofitchildren` with `relativeresizescale`, accordion content parented to the
  button's parent, grid text rows.

Parity against the original (install + screenshots):

- Main menu with remote content forced from a local fixture document (copy shape of
  `MenuContent.xml`, own texts) and the settings menu at 1280×720, 1920×1080,
  2560×1440, 2560×1080 (ultrawide), `hudscale` 0.75/1.25: compare every element
  rectangle (pixel-exact) and the rendered image (tolerance for filtering only).
- States: screenshots of a button, tick box, radio button, slider, dropdown (closed and
  open), text box (normal, hover, focused) in each state; check the double-drawn text
  box/dropdown backgrounds and the unstyled-frame double fill.
- Tooltip next to the right and bottom screen edges.
- Translucent colours: a frame with colour alpha 128 and a text with alpha 204 on a
  known background; measure the resulting pixel values to confirm alpha-only
  multiplication and non-premultiplied blending.
- Accordion: click outside, inside the popup, and on its button while open.
- Sounds: record which sound type each interaction triggers (button, tick box, slider
  drag, dropdown open/select, text box focus).
