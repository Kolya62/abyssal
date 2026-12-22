# XML reading (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes how the original
reads content XML and turns attribute strings into values. Written in our own words;
no code copied.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `S/Serialization/XMLExtensions.cs` (loader settings, all `GetAttribute*` helpers, value parsers, `VariantOf`, `IsOverride`)
- `S/Serialization/SerializableProperty/SerializableProperty.cs` (parsing of `[Serialize]` properties)
- `S/ContentManagement/ContentXElement.cs` (element wrapper that carries the owning package)
- `S/ContentManagement/ContentPackage/ContentPackage.cs` (exact-case child names in `filelist.xml`)
- `S/Utils/SerializableDateTime.cs` (date attributes)
- `S/Prefabs/PrefabCollection.cs` (numeric ids for prefabs)
- `L/Utils/Identifier.cs`, `L/Utils/ToolBoxCore.cs`
- `S/DebugConsole.cs` (error channel, see `content-packages.md` §6.3)
- Build files `Barotrauma/BarotraumaClient/LinuxClient.csproj` (and the other client/server `.csproj`): `InvariantGlobalization` is on
- Install: `Barotrauma.runtimeconfig.json` (`System.Globalization.Invariant: true`)

## 1. Loading a document

- Content files are opened with a reader configured to: **forbid DTDs** (a `<!DOCTYPE>`
  makes loading fail), resolve no external resources, and **drop whitespace-only text
  nodes**. The base URI is set to the file's full path.
- Encoding: chosen by the XML reader from the BOM (UTF-8, UTF-16 LE/BE) or the XML
  declaration; UTF-8 if neither. A UTF-8 BOM is fine and common (Vanilla files have
  one). Non-Unicode encodings in the declaration: UNVERIFIED (.NET supports few without
  extra registration).
- Only the standard XML entities and numeric character references exist (no DTD, so no
  custom entities).
- Failure (missing file, malformed XML, DTD) or a document without root element →
  console **error** naming the file, and the caller gets nothing. Through the error
  channel this fails the load of the package being loaded (`content-packages.md` §6.3).
- The Vanilla package list is loaded with the default .NET loader (no special
  settings).

## 2. Names

XML itself is case-sensitive; the game mostly is not:

- **Element names**: compared through identifiers (case-insensitive) almost everywhere:
  content type names in `filelist.xml`, prefab element names, `Override`, `Clear`,
  child lookups by name (first child with a matching name, ignoring case).
- **Exceptions (case-sensitive)**: in `filelist.xml` the children `Dependency`,
  `FileGroup` and `Conditional` must be spelled exactly like that. Some code paths use
  the raw XML API with an exact name (e.g. the `color` attribute check of
  `<Replace>` in talent descriptions). Treat names as case-insensitive by default and
  keep a list of known exact-case spots.
- **Attribute names**: the first attribute, in document order, whose name equals the
  requested one ignoring case. With both `Name="a"` and `name="b"` present, the earlier
  one wins.
- `[Serialize]` properties: each attribute is matched to a property by name ignoring
  case. Every property is first set to its declared default, then attributes overwrite
  it in document order (so with case-duplicates the **later** one wins here).
- Case-insensitive comparison is .NET ordinal-ignore-case: per UTF-16 unit, simple
  uppercase mapping. Content names are ASCII in practice; behaviour for non-ASCII
  letters is UNVERIFIED.
- Namespaced names are not used in content; lookups compare the full expanded name.

## 3. Culture

All shipped builds run with invariant globalization: number parsing and formatting
always use `.` as the decimal separator and `,` as the group separator, whatever the
user's locale, even in code that does not ask for a specific culture.

## 4. Attribute values

General rules for the helper-based getters:

- Missing attribute → the caller's default.
- **Empty attribute value** (`attr=""`) → also the default for strings, string lists,
  identifiers and content paths. For numbers it is a parse failure (see below).
- Values are not trimmed unless stated.
- "Error" below means a console error (which can fail package loading, see §1).

### 4.1 Booleans

- Helper getter: value is lowercased and trimmed; `true` → true, `false` → false;
  anything else (`1`, `yes`) → **error and `false`**, not the default.
- `[Serialize]` bool: true only if the value equals `true` ignoring case (no trimming);
  anything else is silently false.
- Generic converter (used for tuples and default-value comparisons): .NET boolean
  parsing (`true`/`false`, case-insensitive, surrounding whitespace allowed); failure →
  default.

### 4.2 Integers

- Helper getter (`int`): accepts a very permissive form: surrounding whitespace, leading
  or trailing sign, parentheses for negative, group separators `,`, a decimal point
  whose fraction is all zeros, exponent, the generic currency sign `¤`. If that fails,
  the value is parsed as a float and **truncated toward zero** (`"1.7"` → 1). If that
  fails too → error, default.
- Unsigned 32/16-bit getters: plain integer form only (optional whitespace and sign);
  failure → error, default. 64-bit getter: permissive form as above.
- Integer lists: split on `,`, each item plain integer form; a bad item → error, item
  becomes 0.
- `[Serialize]` int: plain integer form; failure → value silently left at the default.

### 4.3 Floats

- Helper getter: one trailing `f` is removed (`1.5f`), then parsed with `.` as decimal
  separator. Group separators are **allowed and ignored**: `"1,5"` parses as `15`, not
  1.5. Exponents allowed. `Infinity` and `-Infinity` (any case) are numbers too: the gene
  splicer's `autoinjectthreshold` is one. (`NaN` is one as well in the original; no content
  uses it and Abyssal reports it as an error.) Failure → error, default.
- Float lists: split on `,`, each item handled like the single value; bad item → error,
  0.
- `[Serialize]` float: `.` decimal, exponent allowed, no group separators, no `f`
  suffix; failure → silently left at default.

### 4.4 Vectors, points, rectangles, ranges

- Split on `,`. Each component parsed with the permissive number form; a component
  that fails to parse becomes 0 silently.
- Vector2 / Point: exactly 2 components, else **error and zero** (not the default).
- Vector3: exactly 3, else error and zero.
- Vector4: at least 3; a 4th becomes W, else W = 0; fewer than 3 → error and zero.
- Rectangle `x,y,w,h`: the helper getter needs at least 2 components, the
  `[Serialize]` form at least 3; missing components are 0; otherwise error and an empty
  rectangle. Unlike the other compound values, rectangle components use the **plain
  integer form** (optional surrounding whitespace and sign): `"8.5"` or `"1e2"`
  fail and become 0 silently (`submarine-format.md` §2.1).
- Integer range: `"a"` or `"a-b"` with a < b; anything else → error and `0-99`.
- Pair `(a,b)`: must start with `(` and end with `)` and have exactly 2 items, else the
  default.

### 4.5 Colours

Checked in this order:

1. Prefix `gui.` (case-insensitive): a named UI style colour (e.g. `GUI.Orange`). On a
   server, or if the name is unknown: white.
2. Prefix `faction.`: the icon colour of that faction prefab; unknown: white.
3. A MonoGame/XNA named colour, matched case-insensitively (`Red`, `MediumPurple`,
   `Transparent`, …; the full XNA `Color` static list).
4. If the value has no comma:
   - `#RRGGBB` → opaque; `#RRGGBBAA` → with alpha. Hex digits any case. Other lengths
     are read as a number and interpreted as `RRGGBBAA` bits (e.g. `#FFF` gives an odd
     colour; do not rely on it).
   - `{R:r G:g B:b A:a}` (space separated, prefixes case-insensitive, 0–255 ints).
   - Anything else → error, white.
5. With commas: up to 4 components, `.` decimal; missing components stay 1.0. If **any**
   component is above 1.0, **all** components are divided by 255, and alpha becomes 1.0
   if fewer than 4 were given. So `255,0,0` is red, `1,0,0` is red, `0.5,0.5,0.5` is
   grey, but `1,0,0,128` is almost-black with half alpha (because 128 > 1 forces /255
   on all). Unparseable components are 0.
- Float components become bytes as trunc(v × 255) in single precision, clamped to
  0–255 (bundled XNA `Color` constructors, `L/XNATypes/Color.cs`, MIT).
- Colour lists are separated by `;`.

### 4.6 Enums

- Helper getter: enum name ignoring case (also numeric values and comma-joined flag
  names, per .NET enum parsing); else an integer value is accepted as-is; else error,
  default.
- `[Serialize]` enum: same name parsing; failure → error, property unchanged.
- Enum lists: split like string lists (§4.7).

### 4.7 Strings and lists

- Strings are returned exactly as in the XML (after normal XML attribute-value
  normalisation), not trimmed.
- String lists (helper getter): split on ASCII `,` **and** the full-width comma
  `，` (U+FF0C); each item trimmed. Empty items stay as empty strings.
- Identifier lists: same, but empty items are dropped.
- `[Serialize]` string/identifier arrays are split on **`;`**, not on commas.

### 4.8 Identifiers

- Identifiers keep their original spelling (not lowercased) and compare
  case-insensitively, including for lookups and hashing in dictionaries.
- Some prefab types get a numeric 32-bit id for networking: MD5 over the UTF-8 bytes of
  the identifier lowercased; then start from 0 and, for each of the 16 digest bytes in
  order, rotate the 32-bit value left by 5 bits and XOR the byte in. If another
  identifier already has that number, it is incremented until free (warning). An
  override reuses the number of the prefab it overrides. (`S/Prefabs/PrefabCollection.cs`,
  `L/Utils/ToolBoxCore.cs`.) Note that the collision fix depends on load order.

### 4.9 Other types

- Versions: `major.minor[.build[.revision]]`; failure → error, default.
- Dates: see `content-packages.md` §1.1 (`installtime`).
- Content paths: see `content-packages.md` §4. An empty value is "no path".
- `inherit` (preferred) or `variantof`: parent identifier for variants.

### 4.10 Untyped values

Where a value's type is guessed (generic property values): a string containing `.`
that parses as a float → float; else an integer → int; else `true`/`false`
(case-insensitive, trimmed) → bool; else string.

## 5. Element text

Element text (texts, descriptions) is the concatenation of all text nodes under the
element, including nested elements, in document order. Whitespace-only text nodes were
already dropped by the reader; other whitespace is kept.
