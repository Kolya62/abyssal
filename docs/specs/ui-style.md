# UI style, fonts, UI scale and colours (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes how the original
client reads `UIStyle` content, chooses and rasterises fonts, computes UI scale
factors, lays out text and resolves named colours. Written in our own words; no code
copied. Facts marked "derived" follow from reading the code but have not been seen on
screen yet.

Path abbreviations: `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`S/` = `Barotrauma/BarotraumaShared/SharedSource/`, `L/` = `Libraries/`.

## Sources

- `S/ContentManagement/ContentFile/UIStyleFile.cs` (element dispatch, overrides, unload)
- `C/GUI/GUIStyle.cs` (fixed slots for fonts, sprites, sprite sheets, colours, built-in
  colour fallbacks, style lookup, font/size recalculation)
- `C/GUI/GUIPrefab.cs` (font, colour, sprite, sprite-sheet and cursor prefabs; `Size`
  parsing; language overrides; fallback fonts; icon font)
- `C/GUI/ComponentStyle.cs` (component styles)
- `C/Fonts/ScalableFont.cs` (FreeType rasterisation, atlases, metrics, drawing,
  measuring, wrapping)
- `S/Text/TextManager.cs` (special character categories, icon range)
- `C/GUI/GUI.cs` (reference resolution, scale factors, GUI sampler state)
- `C/Items/Inventory.cs` (inventory scale)
- `S/Settings/GameSettings.cs`, `C/Settings/SettingsMenu.cs`, `C/GameMain.cs`
  (graphics settings, slider ranges, effective resolution, reload triggers)
- `C/GUI/GUITextBlock.cs`, `C/GUI/GUIComponent.cs`, `C/Utils/ToolBox.cs`,
  `C/Text/LocalizedString/WrappedLString.cs`
- `S/Text/RichString.cs`, `S/Utils/RichTextData.cs`, `S/Text/LocalizedString/UpperLString.cs`
- `C/GUI/LoadingScreen.cs` (hard-coded fonts of the first-start language prompt)
- `C/Screens/GameScreen.cs`, `C/Screens/MainMenuScreen/MainMenuScreen.cs` (GUI sprite
  batch uses the default blend state)
- `S/Prefabs/PrefabSelector.cs` (override priority)
- `S/Serialization/XMLExtensions.cs` (`ParseColor`, named colour lookup, `IsOverride`)
- `L/XNATypes/Color.cs` (named colour values; MIT, Mono.Xna team)
- `L/SharpFont/Source/` (26.6 fixed-point conversions; `SharpFont.dll.config`)
- Build files `Barotrauma/BarotraumaClient/{Linux,Windows,Mac}Client.csproj` (bundled
  FreeType library names)
- Install: `Content/UI/style.xml`, `Content/UI/Server/PlayStyles.xml`,
  `Content/UI/Social/Social.xml`, `DLC/Home & Harbor/Content/UI/style.xml`,
  `Content/Fonts/`, `freetype6.dll` (version resource 2.9.0), `config_player.xml`

Related specs: `content-packages.md` §5.1–5.2 and §6.3 (load order, override priority,
errors), `xml-reading.md` §4.5–4.6 (colour and enum parsing), `texts.md` (rich text tags).

## 1. UIStyle files

### 1.1 How files combine

- Content type `UIStyle`, client only (servers treat it as an inert file). Hashless and
  not synced (`content-packages.md`). Loaded in the first phase of each package, before
  other content, so colours exist when other XML is parsed.
- Vanilla registers three files: `Content/UI/style.xml`, `Content/UI/Server/PlayStyles.xml`,
  `Content/UI/Social/Social.xml`. Home & Harbor adds `%ModDir%/Content/UI/style.xml`.
- Each element is classified by its name (case-insensitive), first match wins:
  1. `override` → its children are processed as overrides (the flag sticks through any
     depth of nesting).
  2. The name with `Font` appended (only if it does not already end in `Font`) is one of
     the font slots (§1.2) → font prefab for that slot. So `<SubHeading>` and
     `<SubHeadingFont>` are the same slot.
  3. Name is a sprite slot → UI sprite (same attributes as component-style sprites).
  4. Name is a sprite-sheet slot → sprite sheet (`texture`, `rows`, `columns`, …).
  5. Name is a colour slot → colour (§5.1).
  6. `cursor` → cursor set (§1.2).
  7. `style` → transparent container; children processed with the inherited flag.
  8. Anything else → a component style named after the element (§1.3).
- So the root is expected to be `<style>` (vanilla uses `<style>` and `<Style>`) or
  `<override>`. Another root name would itself become a component style with its
  children as child styles (derived).
- Slots are fixed by the program: a mod cannot add new font, colour or sprite slots;
  an unknown name always becomes a component style. Conversely a component style named
  e.g. `Large`, `Small`, `Icon`, `Digital` or `Hotkey` would be taken as a font.
- Each slot and each component-style name has one base and any number of overrides,
  ranked exactly as prefabs in `content-packages.md` §5.2 (override from the
  highest-priority package wins; base if none). A second base with the same name from
  any file raises the "already exists; try overriding" error (§6.3 there). An override
  replaces the whole element; attributes and children are not merged (e.g. the DLC
  overrides `MainMenuBackground` wholesale).
- Unloading a file removes everything it defined; rankings are re-sorted after every
  change. All prefabs are built at load, including shadowed ones (fonts are rasterised
  even if overridden).

### 1.2 Slots

- **Fonts** (9): `Font`, `UnscaledSmallFont`, `SmallFont`, `LargeFont`, `SubHeadingFont`,
  `DigitalFont`, `HotkeyFont`, `MonospacedFont`, `IconFont`. Vanilla defines the first
  eight; `IconFont` exists only in the Home & Harbor style file. Without the DLC the icon
  slot is empty and every `‖icon:…‖` tag becomes `?` (`texts.md`).
- **Sprites**: `SubmarineLocationIcon`, `Arrow`, `SpeechBubbleIcon`, `SpeechBubbleIconSliced`,
  `InteractionLabelBackground`, `BrokenIcon`, `YouAreHereCircle`, `SubLocationIcon`,
  `ShuttleIcon`, `WreckIcon`, `CaveIcon`, `OutpostIcon`, `RuinIcon`, `EnemyIcon`,
  `CorpseIcon`, `BeaconIcon`, `Radiation`, `UIGlow`, `TalentGlow`, `PingCircle`,
  `UIGlowCircular`, `UIGlowSolidCircular`, `UIThermalGlow`, `ButtonPulse`,
  `WalletPortraitBG`, `CrewWalletIconSmall`, `EndRoundButtonPulse`, `IconOverflowIndicator`.
- **Sprite sheets**: `RadiationAnimSpriteSheet`, `SavingIndicator`, `GenericThrobber`,
  `FocusIndicator`.
- **Cursor**: `<Cursor>` with `<Sprite state="…">` children; states `Default`, `Hand`,
  `Move`, `IBeam`, `Dragging`, `Waiting`, `WaitingBackground` (enum parse rules of
  `xml-reading.md` §4.6; missing → `Default`).
- **Colours**: §5.1.

### 1.3 Component styles (overview)

- Attributes: `color` (default transparent); `hovercolor`, `selectedcolor`,
  `disabledcolor`, `pressedcolor` (default: `color`); `outlinecolor` (transparent);
  `textcolor` (black); `hovertextcolor`, `pressedtextcolor`, `selectedtextcolor`,
  `disabledtextcolor` (default: `textcolor`); `hoverselectedtextcolor` (default:
  `hovertextcolor`); `padding` (left, top, right, bottom px); `spritefadetime`,
  `colorfadetime`; `colortransition` (`Linear`, `Smooth`, `Smoother`, `EaseIn`, `EaseOut`,
  `Exponential`, case-insensitive, default `Linear`); `fallbackstate`; `font` (a font
  slot name, `Font` suffix optional); `forceuppercase`.
- Children: `Sprite` (optional `state` = `None`/`Hover`/`Pressed`/`Selected`/
  `HoverSelected`, parsed **case-sensitively**, anything else → `None`; without `state`
  the sprite is used for every state; several sprites per state allowed), `Size` (§1.4),
  and any other element = a **child style** used for sub-components (looked up by the
  explicit style name or by the component type name, e.g. `GUITextBlock` inside a
  `GUIButton` style). Duplicate child names: error, the later one wins.
- A style is looked up by name (case-insensitive); a missing style logs an error and
  leaves the component unstyled.
- A text block takes the style's font slot if the style names one, or `Font` when it has
  no font yet. An unknown font name is not handled gracefully in the original
  (UNVERIFIED what the user sees; treat as content error and fall back to `Font`).

### 1.4 `Size` children (styles and fonts)

- Attributes `maxresolution="w,h"` (missing = unlimited) plus `width`/`height` (styles) or
  `size` (fonts). The **first** `Size` in document order with screen width ≤ w **and**
  screen height ≤ h is used. Example: 1920×1200 skips a `1920,1080` entry.
- Values are integer pixels, or `<n>vw` / `<n>vh` = n % of the screen width/height,
  truncated to an integer (single-precision maths; e.g. 1.2vh at 2160 → 25).
- Style width/height of 0 mean "not set". Sizes are re-evaluated on resolution change.

## 2. Fonts

### 2.1 Font element

| Attribute / child | Meaning |
|---|---|
| `file` | font file (content path, `%ModDir%` allowed) |
| `dynamicloading` | `false`: all glyphs rasterised at load; `true`: on first use |
| `forceuppercase` | text drawn with this font is upper-cased (§4.4) |
| `iscjk`, `isjapanese` | font claims that character category (default `false`) |
| `iscyrillic` | default **`true`** (assumed for compatibility) |
| `size` (on the font element) | **ignored**; vanilla `LargeFont size="28"` has no effect |
| `<Size>` | size table (§1.4, §2.3) |
| `<override language="A,B" …>` | per-language replacement and fallback source (§2.2, §2.4) |
| `<Icons>` | icon glyph font (§2.6) |

### 2.2 Choice by active language

- Active language = `language` attribute of the `config_player.xml` root (identifier,
  case-insensitive; vanilla names: `English`, `German`, `French`, `Russian`, `Polish`,
  `Turkish`, `Brazilian Portuguese`, `Castilian Spanish`, `Latinamerican Spanish`,
  `Japanese`, `Korean`, `Simplified Chinese`, `Traditional Chinese`).
- The first `override` child (document order) whose comma-separated `language` list
  contains the active language supplies `file`, `dynamicloading`, the category flags
  and optionally `<Size>` children. Flags not written on the override take their
  defaults, not the parent's (so `iscyrillic` is true again). `forceuppercase` always
  comes from the font element.
- No matching override → the font element's own attributes.
- Fonts are rebuilt lazily on first use after a language change, and eagerly on a
  resolution change or a text-scale change (difference above 2⁻⁷). HUD scale changes do
  not rebuild fonts.

### 2.3 Pixel size

- TS = `textscale` setting. Sizes use .NET rounding (half to even).
- Font element with an active language override that has a matching `<Size>`:
  size = round(round(raw × TS) × TS) — TS is applied **twice** (derived; no effect at
  TS = 1).
- Otherwise the first matching `<Size>` of the font element: round(raw × TS);
  none matches: round(14 × TS).
- The result is the FreeType nominal pixel size (em height in px; width follows).
  Font size does **not** depend on HUD scale; resolution only matters through the table.
- `UnscaledSmallFont` is a constant 24 px (× TS despite its name).

Vanilla sizes at TS = 1 (derived from `style.xml`):

| Resolution | Font | Small | SubHeading | Large | Digital | Hotkey | Monospaced |
|---|---|---|---|---|---|---|---|
| 1280×720 | 12 | 10 | 13 | 28 | 28 | 8 | 14 |
| 1920×1080 | 14 | 12 | 16 | 32 | 32 | 12 | 16 |
| 1920×1200 | 16 | 14 | 18 | 40 | 40 | 14 | 18 |
| 2560×1440 | 16 | 14 | 20 | 40 | 40 | 14 | 18 |
| 3440×1440 | 21 | 17 | 21 | 36 | 41 | 17 | 20 |
| 3840×2160 | 32 | 25 | 32 | 54 | 62 | 25 | 30 |

Language overrides of `LargeFont` have their own table (20/22/25/32 at the four
breakpoints, then 2.3vh; Simplified Chinese/Korean use a flat 36 instead of 2.3vh).

### 2.4 Per-string font choice and fallbacks

Character categories (UTF-16 code units; a string's categories are the union over all
its characters):

| Category | Ranges |
|---|---|
| CJK | U+1100–11FF, U+2580–259F (block elements), U+2E80–2EFF, U+3000–303F, U+3130–318F, U+3200–32FF, U+3300–33FF, U+3400–4DBF, U+4E00–9FFF, U+AC00–D7AF, U+FE30–FE4F, U+FF00–FFEF |
| Japanese | U+3040–309F (hiragana), U+30A0–30FF (katakana) |
| Cyrillic | U+0400–04FF, U+0500–052F, U+1C80–1C8F, U+2DE0–2DFF, U+A640–A69F |

Kana are **not** CJK in this scheme.

- Every draw, measure and wrap call picks **one** font for the whole string:
  - no category, or the main font claims every category of the string → main font;
  - otherwise the fallback font for exactly that single category, if one exists;
  - otherwise the CJK fallback, if one exists; otherwise the main font.
  A string mixing two categories (e.g. kanji + kana = CJK+Japanese) therefore never
  matches a single-category fallback and goes to the CJK fallback.
- Fallbacks are built for each category the main font does not claim:
  - The `override` children are scanned **from last to first, ignoring their language**,
    for one claiming the category (remember `iscyrillic` defaults to true). Its size:
    its own matching `<Size>` × TS, else main size × TS (TS applied again); an explicit
    integer `size` attribute on the override, if present, replaces this (unscaled).
  - None found: CJK → `Content/Fonts/NotoSans/NotoSansCJKsc-Bold.otf`, Cyrillic →
    `Content/Fonts/Oswald-Bold.ttf`, both dynamic, at the main font's size. Japanese has
    no hard-coded fallback.
  - Fallbacks copy the main font's `forceuppercase`.
- **No per-glyph fallback.** A character the chosen font has no glyph for gets zero
  advance and draws nothing. Only characters outside the rasterised range (static
  fonts: control characters other than `\n`, e.g. tab) look up U+25A1 □ instead, which
  vanilla Exo 2/Bebas fonts lack (so nothing), while SourceCodePro has it (a tab in
  MonospacedFont shows □). Dynamic fonts never use □. Supplementary-plane
  characters (emoji) are surrogate pairs and render as nothing.

Resulting vanilla fonts (derived; files under `Content/Fonts/`, `dyn` = dynamic):

| Slot | Default | Russian | Simplified Chinese, Korean | Traditional Chinese | Japanese |
|---|---|---|---|---|---|
| Font, SmallFont, UnscaledSmallFont, IconFont | Exo2-SemiBold.otf | same | NotoSansCJKsc-Medium (dyn) | NotoSansTC-Medium (dyn) | NotoSansJP-Medium (dyn) |
| SubHeadingFont | Exo2-Bold.ttf | same | NotoSansCJKsc-Bold (dyn) | NotoSansTC-Bold (dyn) | NotoSansJP-Bold (dyn) |
| LargeFont | BebasNeue-Regular.otf | Oswald-Bold.ttf (dyn) | NotoSansCJKsc-Bold (dyn) | NotoSansTC-Bold (dyn) | NotoSansJP-Bold (dyn) |
| DigitalFont / HotkeyFont / MonospacedFont | Segment7Standard / Exo2-SemiBold / SourceCodePro-Semibold.otf | same | same | same | same |

Fallbacks in any language (e.g. CJK player names in an English UI):

- Font-family slots and SubHeading: CJK → NotoSansCJKsc (Medium/Bold; the last override
  claiming CJK is the "Simplified Chinese,Korean" one, so TC is never a fallback);
  kana-only → NotoSansJP; Cyrillic → main font (Exo 2 has Cyrillic).
- LargeFont (claims nothing): CJK → NotoSansCJKsc-Bold, kana-only → NotoSansJP-Bold,
  Cyrillic → Oswald-Bold, each at the override's own size table.
- Digital, Hotkey, Monospaced: CJK and kana → hard-coded NotoSansCJKsc-Bold; Cyrillic →
  main font (Segment7 has no Cyrillic, so invisible).
- **Japanese UI**: the Japanese overrides claim only Japanese (+Cyrillic), not CJK.
  Every string containing a kanji, CJK punctuation (U+3000 block, e.g. 、。「」) or
  full-width form is drawn with the **NotoSansCJKsc** fallback (Simplified-Chinese glyph
  shapes); only kana-only strings use NotoSansJP. Derived, UNVERIFIED on screen.
- Korean uses the SC face (it contains Hangul); NotoSansJP lacks Hangul.
- Latin letters missing from a CJK face (e.g. `ł`, `ğ` in NotoSans CJK/JP) disappear
  in CJK-language UIs, because a Latin-only string uses the main (CJK) font.
- The first-start language prompt uses hard-coded `NotoSans/NotoSans-Bold.ttf`
  (static) and `NotoSans/NotoSansCJKsc-Bold.otf` (dynamic, for names containing CJK
  characters) at trunc(30 × height / 1080) px.

### 2.5 Rasterisation, metrics and drawing

- Library: FreeType through SharpFont. The Windows build ships FreeType 2.9.0; the Linux
  build ships its own `libfreetype6.so` (version UNVERIFIED). Driver properties are left
  at their defaults (for 2.9 that means the v40 TrueType interpreter; UNVERIFIED for the
  shipped build).
- Glyphs are loaded with default flags and the normal target (full native hinting for
  hinted fonts, auto-hinter otherwise, as FreeType decides) and rendered in normal mode:
  8-bit greyscale antialiasing, no LCD filtering, no gamma correction.
- Atlases: 1024×1024 RGBA textures. A glyph texel is white RGB with alpha = coverage.
  Glyphs are packed left to right with a 2 px gap; a row is as tall as its tallest glyph
  + 2; a new texture starts when one is full. Static fonts rasterise every code point in
  U+0020–U+FFFF present in the font at load; dynamic fonts add each new character the
  first time it is measured or drawn. A glyph larger than the atlas is a fatal error.
- Metrics (all in pixels at the rasterised size):
  - **base height** = floor of the hinted bounding-box height of glyph `T` (U+0054);
    for an icon font, of U+E000;
  - **line height** = 1.8 × base height (fractional, not rounded);
  - **baseline** = floor(1.4 × base height) below the top of the line (integer maths).
    A glyph bitmap is placed at pen x + bitmap-left, line top + baseline − bitmap-top.
    The font's ascender, descender and line gap are never used;
  - **advance** = the hinted horizontal advance (26.6 → float; integral with hinting,
    UNVERIFIED for every font). Empty glyphs (space) keep their advance (negative → 0);
  - no kerning, ligatures, shaping or bidi; one glyph per UTF-16 code unit.
- Drawing a string:
  - glyph quads are drawn at pen + offset × scale; the text block's text scale scales
    quads and advances (the bitmap is stretched, not re-rasterised);
  - GUI sampler: linear filtering, wrap addressing, mip LOD bias −0.8;
  - `\n`: x returns to the start; line n starts at start y + ceil(n × line height ×
    scale);
  - centre/right alignment inside a multi-line string: each line shifted left by its
    full (right) or half (centre) advance sum, rounded to whole px; the sum includes
    trailing spaces;
  - blending: the GUI sprite batch is begun without an explicit blend state, and the
    bundled MonoGame fork's default is **non-premultiplied** alpha blending; textures
    (glyph atlases included) are uploaded without premultiplication. So white glyph
    texels with alpha = coverage give colour × coverage + destination × (1 − coverage ×
    alpha). Settled from `M/Graphics/SpriteBatch.cs` and `M/Graphics/States/BlendState.cs`
    (see `gui-layout.md` §1); matches what Abyssal observed (premultiplied blending drew
    solid boxes).
- Text-block extras: shadow = black copy offset by max(trunc(2 × GUI scale), 1) px on
  both axes; outline = four copies at the diagonal (±1, ±1) offsets. The draw position
  is truncated to whole pixels (default on).
- Measuring: width = the widest line's advance sum; height = line height × line count
  (an optional mode uses base height for the first line). A text block measures empty
  text as one space.

### 2.6 Icon font

- The last `<Icons>` child of a font element defines it: `file`, `iconrange="a,b"`
  (decimal code points, default all; H&H: 57344–57424 = U+E000–E050), size from its
  `<Size>` children × TS (or an explicit `size` attribute). The font's PostScript glyph
  names for code points in the range form a name → code point map (error if the font
  has no glyph names). It is rasterised statically over U+E000–U+F8FF.
- Only a font slot whose element has `<Icons>` draws icons (vanilla+DLC: `IconFont`).
  A private-use character the main font has no bitmap for is drawn from the icon font,
  scaled by main line height ÷ icon line height; its advance is scaled the same way.
- Rich text `‖icon:name‖` (`texts.md`) inserts the mapped code point (name
  case-insensitive).

## 3. UI scale

- Reference resolution 1920×1080. W×H = back-buffer size: `width`/`height` from the
  config (≤ 0 → desktop size); `BorderlessWindowed` always uses the desktop size;
  `Windowed` is clamped to the desktop size.
- Ultrawide when W/H > 2.3; then UI width = trunc(H × 1920/1080), else UI width = W.
- **GUI scale** = (UI width/1920 + H/1080) / 2 × `hudscale`.
- x scale = UI width/1920 × `hudscale`; y scale = H/1080 × `hudscale`. Integer helpers
  truncate, floor or ceil the scaled value.
- Sliced-sprite scale = 1 when |1 − GUI scale| < 0.1, else GUI scale.
- **Aspect-ratio adjustment** j = 1 − (1.4 − W/H) when W/H < 1.4, else 1 (uses W, the
  back-buffer width). Some layouts multiply a relative width by it so narrow screens
  (4:3, 5:4) get narrower boxes: the sub editor's colour picker
  (`sub-editor/03-properties.md` §3.7) and the upgrade store's detail column
  (`campaign-ui/03-upgrades-shipyard.md`). 1280×1024: j = 0.85.
- **Inventory scale** = (W/1920 + H/1080) / 2.5 × `inventoryscale` (uses W, not the
  ultrawide-limited width; 0.8 at 1920×1080).
- Text: font pixel sizes come from §2.3 (resolution table + `textscale`); some layouts
  also multiply fixed spacings by `textscale`.
- `config_player.xml`: root attribute `language`; `<graphicssettings>` (also read as
  `<graphicsmode>`) attributes `width`, `height`, `displaymode` (`Fullscreen`,
  `Windowed`, `BorderlessWindowed`), `display`, `hudscale`, `inventoryscale`,
  `textscale` (all scales default 1.0).
- The settings menu offers 0.75–1.25 for all three scales (51 steps). Values from the
  file are not clamped on load (no clamp found; UNVERIFIED).
- A declared minimum supported resolution is 1024×540 (enforcement UNVERIFIED).

| Resolution | ultrawide | UI width | GUI scale (HUD 1) | inventory scale |
|---|---|---|---|---|
| 1280×720 | no | 1280 | 0.667 | 0.533 |
| 1920×1080 | no | 1920 | 1.000 | 0.800 |
| 2560×1440 | no | 2560 | 1.333 | 1.067 |
| 2560×1080 | yes | 1920 | 1.000 | 0.933 |
| 3440×1440 | yes | 2560 | 1.333 | 1.250 |
| 1280×1024 | no | 1280 | 0.807 | 0.646 |

## 4. Text layout

### 4.1 Wrapping

Implemented per font in pixel units; a text block wraps to (inner width ÷ text scale).

- An explicit `\n` always breaks.
- Characters accumulate on the line until adding the next one would reach or exceed
  the width (≥, not >). Then:
  - a whitespace character directly after a non-whitespace one is squeezed onto the
    current line (it takes only the remaining width);
  - otherwise, if the line contains a **break opportunity**, the line ends right
    after the last one and wrapping restarts with the following character;
  - otherwise the line breaks before the current character (long words are split
    anywhere).
- Break opportunities: any whitespace, and any single character in the CJK category
  (break allowed **after** it). Kana are not break opportunities, so kana-only runs
  only break at whitespace or forcibly.
- The breaking whitespace stays at the end of the previous line (it is not removed and
  counts for right/centre alignment). No hyphenation, no kinsoku (forbidden line-start
  or line-end characters), no Unicode line-break algorithm.
- Wrapping is done on the rich-text-sanitised string with the font chosen for that
  string (§2.4).
- The "longest word" helper (used for minimum widths) splits on the same opportunities.

### 4.2 Upper case

- Sources: font `forceuppercase` (vanilla: SubHeadingFont, DigitalFont), component
  style `forceuppercase`, and a per-text-block override (inherit / yes / no).
- Upper-casing is culture-invariant (the game runs with invariant globalization), so
  `ß` stays `ß`, Turkish `i` becomes `I`.
- It happens on the raw string **before** rich-text parsing; tag keywords, `gui.`
  names, hex colours and icon names are all case-insensitive, so tags survive. Fonts
  with the flag also upper-case at draw time.

### 4.3 Rich text in layout

- Colour ranges refer to character indices of the sanitised (tag-free) text; when
  drawing wrapped text each inserted line break shifts later ranges by one. Texts that
  also contain explicit `\n` may shift differently (UNVERIFIED).
- A range with a colour uses colour × the block's alpha; `color:null` means the block's
  colour; a range carrying `metadata` is drawn 50 % blended towards white.

### 4.4 Fitting and truncation

- Auto-scaling text blocks shrink the text scale to min(width ratio, height ratio)
  − 0.01, never below 0.1, and reset it to 1 when the text changes.
- Single-line truncation appends ASCII `...`: characters are measured one by one
  starting from the width of `...`; at the first overflow at index i the result is the
  first max(i − 2, 1) characters + `...`. Height truncation drops whole lines and
  appends `...`.
- Text position inside a block: padding, then alignment flags; position and origin are
  truncated to whole pixels.

## 5. Colours

### 5.1 Named UI colours

- A colour slot element is `<Name color="…"/>` (colour syntax: `xml-reading.md` §4.5;
  missing `color` → white). Overrides follow §1.1. With no definition at all the
  built-in fallback applies. The vanilla `style.xml` values equal the fallbacks.
- Referenced as `gui.<Name>` (prefix and name case-insensitive) wherever colours are
  parsed: XML attributes, rich-text `color:` tags. The value is resolved at parse time
  (later style changes do not update already parsed values; derived). On a server
  `gui.` colours resolve to white.

| Name | RGBA | Name | RGBA |
|---|---|---|---|
| `Green` | 154,213,163,255 | `ItemQualityColorPoor` | 128,128,128,255 |
| `Orange` | 243,162,50,255 | `ItemQualityColorNormal` | 255,255,255,255 |
| `Red` | 245,105,105,255 | `ItemQualityColorGood` | 144,238,144,255 |
| `Blue` | 126,211,224,255 | `ItemQualityColorExcellent` | 173,216,230,255 |
| `Yellow` | 255,255,0,255 | `ItemQualityColorMasterwork` | 147,112,219,255 |
| `ModdedServerColor` | 154,185,160,255 | `ColorReputationVeryLow` | 192,60,60,255 |
| `DlcServerColor` | 126,242,255,255 | `ColorReputationLow` | 203,145,23,255 |
| `ColorInventoryEmpty` | 245,105,105,255 | `ColorReputationNeutral` | 228,217,167,255 |
| `ColorInventoryHalf` | 243,162,50,255 | `ColorReputationHigh` | 51,152,64,255 |
| `ColorInventoryFull` | 96,222,146,255 | `ColorReputationVeryHigh` | 71,160,164,255 |
| `ColorInventoryBackground` | 56,56,56,255 | `InteractionLabelColor` | 255,255,255,255 |
| `ColorInventoryEmptyOverlay` | 125,125,125,255 | `InteractionLabelHoverColor` | 0,255,255,255 |
| `TextColorNormal` | 228,217,167,255 | `EquipmentSlotIconColor` | 99,70,64,255 |
| `TextColorBright` | 255,255,255,255 | `BuffColorLow` | 66,170,73,255 |
| `TextColorDark` | 0,0,0,230 | `BuffColorMedium` | 110,168,118,255 |
| `TextColorDim` | 153,153,153,153 | `BuffColorHigh` | 154,213,163,255 |
| `HealthBarColorLow` | 255,0,0,255 | `DebuffColorLow` | 243,162,50,255 |
| `HealthBarColorMedium` | 255,165,0,255 | `DebuffColorMedium` | 155,55,55,255 |
| `HealthBarColorHigh` | 78,114,88,255 | `DebuffColorHigh` | 228,27,27,255 |
| `HealthBarColorPoisoned` | 100,150,0,255 | | |

Item quality → colour: −1 Poor, 1 Good, 2 Excellent, 3 Masterwork, anything else Normal.

### 5.2 XNA/MonoGame named colours

Matched case-insensitively by name (`xml-reading.md` §4.5 step 3). The set is every
public static colour property of the bundled XNA `Color` type: the 140 CSS/X11 names
(as in CSS, `DarkGray` 169 is lighter than `Gray` 128), plus `Transparent`,
`TransparentBlack` and `MonoGameOrange` — 143 in total. All are opaque except the two
transparent ones.

| Name | RGBA | Name | RGBA | Name | RGBA |
|---|---|---|---|---|---|
| `AliceBlue` | 240,248,255,255 | `Gold` | 255,215,0,255 | `Navy` | 0,0,128,255 |
| `AntiqueWhite` | 250,235,215,255 | `Goldenrod` | 218,165,32,255 | `OldLace` | 253,245,230,255 |
| `Aqua` | 0,255,255,255 | `Gray` | 128,128,128,255 | `Olive` | 128,128,0,255 |
| `Aquamarine` | 127,255,212,255 | `Green` | 0,128,0,255 | `OliveDrab` | 107,142,35,255 |
| `Azure` | 240,255,255,255 | `GreenYellow` | 173,255,47,255 | `Orange` | 255,165,0,255 |
| `Beige` | 245,245,220,255 | `Honeydew` | 240,255,240,255 | `OrangeRed` | 255,69,0,255 |
| `Bisque` | 255,228,196,255 | `HotPink` | 255,105,180,255 | `Orchid` | 218,112,214,255 |
| `Black` | 0,0,0,255 | `IndianRed` | 205,92,92,255 | `PaleGoldenrod` | 238,232,170,255 |
| `BlanchedAlmond` | 255,235,205,255 | `Indigo` | 75,0,130,255 | `PaleGreen` | 152,251,152,255 |
| `Blue` | 0,0,255,255 | `Ivory` | 255,255,240,255 | `PaleTurquoise` | 175,238,238,255 |
| `BlueViolet` | 138,43,226,255 | `Khaki` | 240,230,140,255 | `PaleVioletRed` | 219,112,147,255 |
| `Brown` | 165,42,42,255 | `Lavender` | 230,230,250,255 | `PapayaWhip` | 255,239,213,255 |
| `BurlyWood` | 222,184,135,255 | `LavenderBlush` | 255,240,245,255 | `PeachPuff` | 255,218,185,255 |
| `CadetBlue` | 95,158,160,255 | `LawnGreen` | 124,252,0,255 | `Peru` | 205,133,63,255 |
| `Chartreuse` | 127,255,0,255 | `LemonChiffon` | 255,250,205,255 | `Pink` | 255,192,203,255 |
| `Chocolate` | 210,105,30,255 | `LightBlue` | 173,216,230,255 | `Plum` | 221,160,221,255 |
| `Coral` | 255,127,80,255 | `LightCoral` | 240,128,128,255 | `PowderBlue` | 176,224,230,255 |
| `CornflowerBlue` | 100,149,237,255 | `LightCyan` | 224,255,255,255 | `Purple` | 128,0,128,255 |
| `Cornsilk` | 255,248,220,255 | `LightGoldenrodYellow` | 250,250,210,255 | `Red` | 255,0,0,255 |
| `Crimson` | 220,20,60,255 | `LightGray` | 211,211,211,255 | `RosyBrown` | 188,143,143,255 |
| `Cyan` | 0,255,255,255 | `LightGreen` | 144,238,144,255 | `RoyalBlue` | 65,105,225,255 |
| `DarkBlue` | 0,0,139,255 | `LightPink` | 255,182,193,255 | `SaddleBrown` | 139,69,19,255 |
| `DarkCyan` | 0,139,139,255 | `LightSalmon` | 255,160,122,255 | `Salmon` | 250,128,114,255 |
| `DarkGoldenrod` | 184,134,11,255 | `LightSeaGreen` | 32,178,170,255 | `SandyBrown` | 244,164,96,255 |
| `DarkGray` | 169,169,169,255 | `LightSkyBlue` | 135,206,250,255 | `SeaGreen` | 46,139,87,255 |
| `DarkGreen` | 0,100,0,255 | `LightSlateGray` | 119,136,153,255 | `SeaShell` | 255,245,238,255 |
| `DarkKhaki` | 189,183,107,255 | `LightSteelBlue` | 176,196,222,255 | `Sienna` | 160,82,45,255 |
| `DarkMagenta` | 139,0,139,255 | `LightYellow` | 255,255,224,255 | `Silver` | 192,192,192,255 |
| `DarkOliveGreen` | 85,107,47,255 | `Lime` | 0,255,0,255 | `SkyBlue` | 135,206,235,255 |
| `DarkOrange` | 255,140,0,255 | `LimeGreen` | 50,205,50,255 | `SlateBlue` | 106,90,205,255 |
| `DarkOrchid` | 153,50,204,255 | `Linen` | 250,240,230,255 | `SlateGray` | 112,128,144,255 |
| `DarkRed` | 139,0,0,255 | `Magenta` | 255,0,255,255 | `Snow` | 255,250,250,255 |
| `DarkSalmon` | 233,150,122,255 | `Maroon` | 128,0,0,255 | `SpringGreen` | 0,255,127,255 |
| `DarkSeaGreen` | 143,188,139,255 | `MediumAquamarine` | 102,205,170,255 | `SteelBlue` | 70,130,180,255 |
| `DarkSlateBlue` | 72,61,139,255 | `MediumBlue` | 0,0,205,255 | `Tan` | 210,180,140,255 |
| `DarkSlateGray` | 47,79,79,255 | `MediumOrchid` | 186,85,211,255 | `Teal` | 0,128,128,255 |
| `DarkTurquoise` | 0,206,209,255 | `MediumPurple` | 147,112,219,255 | `Thistle` | 216,191,216,255 |
| `DarkViolet` | 148,0,211,255 | `MediumSeaGreen` | 60,179,113,255 | `Tomato` | 255,99,71,255 |
| `DeepPink` | 255,20,147,255 | `MediumSlateBlue` | 123,104,238,255 | `Transparent` | 0,0,0,0 |
| `DeepSkyBlue` | 0,191,255,255 | `MediumSpringGreen` | 0,250,154,255 | `TransparentBlack` | 0,0,0,0 |
| `DimGray` | 105,105,105,255 | `MediumTurquoise` | 72,209,204,255 | `Turquoise` | 64,224,208,255 |
| `DodgerBlue` | 30,144,255,255 | `MediumVioletRed` | 199,21,133,255 | `Violet` | 238,130,238,255 |
| `Firebrick` | 178,34,34,255 | `MidnightBlue` | 25,25,112,255 | `Wheat` | 245,222,179,255 |
| `FloralWhite` | 255,250,240,255 | `MintCream` | 245,255,250,255 | `White` | 255,255,255,255 |
| `ForestGreen` | 34,139,34,255 | `MistyRose` | 255,228,225,255 | `WhiteSmoke` | 245,245,245,255 |
| `Fuchsia` | 255,0,255,255 | `Moccasin` | 255,228,181,255 | `Yellow` | 255,255,0,255 |
| `Gainsboro` | 220,220,220,255 | `MonoGameOrange` | 231,60,0,255 | `YellowGreen` | 154,205,50,255 |
| `GhostWhite` | 248,248,255,255 | `NavajoWhite` | 255,222,173,255 |  |  |

## 6. Test plan

Unit tests (hand-written fixtures, no install files):

- Dispatch: a fixture style file with `<style>`, nested `<style>`, `<Override>`, a font
  written as `<SubHeading>`, a colour slot, an unknown name, and a root other than
  `style`; check which slot or component style each lands in.
- Override ranking across three fake packages; duplicate base → error.
- `Size` selection: first match in document order, both dimensions; `vh`/`vw`
  truncation in single precision (1.2vh @2160 = 25, 2.9vh @1440 = 41); the table in
  §2.3 for all vanilla-shaped breakpoints; TS 0.75/1.25 including the double TS on
  language overrides and fallbacks; font element `size` attribute ignored.
- Category detection for mixed strings; font choice per §2.4 (Japanese kanji+kana →
  CJK fallback; LargeFont Cyrillic → Russian override; DigitalFont CJK → hard-coded).
- Glyph-missing behaviour: zero advance, nothing drawn; tab on a static font.
- Wrapping: break at last space, squeezed trailing space, forced split of a long word,
  CJK break after each ideograph, kana run not broken, `≥` width rule, trailing space
  kept on the line.
- Truncation `...` rule (i − 2); auto-scale −0.01 and 0.1 floor.
- Scale formulas: the §3 table, ultrawide threshold just above and below 2.3.
- Named colours: all 143 names case-insensitive; `gui.` names; fallbacks when a slot
  is not defined.

Parity against the original (install + FreeType 2.9 harness):

- Metric dump: for each vanilla font at 1920×1080 sizes, record base height, line
  height and advances of `The quick brown fox 0123456789` with FreeType 2.9 default
  load flags; compare with our rasteriser (must be identical integers).
- Screenshots (main menu, settings, a tooltip, chat) at 1280×720, 1920×1080,
  2560×1440, 3440×1440, 3840×2160; `textscale` 0.75/1.25; `hudscale` 0.75/1.25.
  Compare text bounding boxes (± 0 px for position, line spacing = 1.8 × base height)
  and per-pixel glyph coverage on a flat background (tolerance for blending only).
- Languages English, Russian, Simplified Chinese, Korean, Japanese, Traditional
  Chinese: check face per slot (§2.4 table). For Japanese, render a string with
  kanji whose SC and JP shapes differ (e.g. 直, 骨, 海) to confirm the SC-face finding.
- Mixed content: Chinese player name in an English chat, Cyrillic header in
  LargeFont under English (Oswald expected), emoji and tab in chat (invisible),
  `ł` in a Chinese UI (invisible).
- Edge brightness: white text on black; compare edge texel values with a
  coverage-correct blend to confirm §2.5 blending.
- Wrapping: long tooltips in English and Simplified Chinese; compare line break
  positions character for character.
