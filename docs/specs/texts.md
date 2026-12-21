# Texts / localisation (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Covers `Text` content files
("infotexts"), lookup, fallback and language selection. Written in our own words; no
code copied.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`.

## Sources

- `S/ContentManagement/ContentFile/TextFile.cs` (loading/unloading/sorting text files)
- `S/Text/TextPack.cs` (file format, entry parsing, `LanguageIdentifier`)
- `S/Text/TextManager.cs` (registry, lookup entry points, variables, language checks)
- `S/Text/LocalizedString/TagLString.cs` (lookup and English fallback)
- `S/Text/LocalizedString/FallbackLString.cs`, `ReplaceLString.cs`, `FormattedLString.cs`, `InputTypeLString.cs`, `ServerMsgLString.cs`, `LocalizedString.cs`
- `S/Text/RichString.cs`, `S/Utils/RichTextData.cs` (inline colour/icon tags)
- `S/Settings/GameSettings.cs` (`language` setting and defaults)
- `S/Settings/ServerLanguageOptions.cs` (`Data/languageoptions.xml`)
- `C/GameMain.cs`, `C/GUI/LoadingScreen.cs` (first-launch language prompt)
- `S/Serialization/XMLExtensions.cs` (`ElementInnerText`)
- Install: `Content/Texts/*/*.xml`, `Content/ContentPackages/Vanilla.xml`, `Data/languageoptions.xml`, `config_player.xml`

## 1. Text files

Listed in a package as `<Text file="..."/>`. Type `Text`: not synced in multiplayer,
but its content is part of the package hash (`content-hash.md` §2.3). Text files load
before other content of the same package.

### 1.1 Root element

- The root element name is **not checked**. Vanilla uses `infotexts`.
- If the root element itself is `Override` (case-insensitive), every entry in the file is
  an override, and the root attributes below are read from that `Override` element.

Root attributes:

| Attribute | Default | Meaning |
|---|---|---|
| `language` | `English` (missing or empty; a warning is logged when missing) | Language the file belongs to. Any string is accepted; it is a case-insensitive identifier. A mod can add a whole new language. |
| `translatedname` | the `language` value | Name of the language in itself; shown in the language picker and settings. Taken from the first loaded file of that language. |
| `nowhitespace` | `false` | Read but **not used anywhere** in 1.15.40.0. Vanilla sets it to `true` for Japanese, Korean and both Chinese variants. |

Vanilla language identifiers (from the shipped files): `English`, `German`, `French`,
`Russian`, `Polish`, `Turkish`, `Japanese`, `Korean`, `Simplified Chinese`,
`Traditional Chinese`, `Brazilian Portuguese`, `Castilian Spanish`,
`Latinamerican Spanish`.

### 1.2 Entries

- Every direct child element of the root is one entry, except `Override` elements.
- An `Override` child (any depth of nesting: `Override` inside `Override`) contributes
  its own direct children as **override** entries.
- Key = the element's local name, used as a case-insensitive identifier. Keys often
  contain dots (`crewwallet.salary.over100toolitp`).
- Value = all text under the element concatenated (nested elements' text included,
  tags dropped), then these replacements applied in this order, each over the whole
  string:
  1. the two characters `\` `n` → a newline;
  2. `&amp;` → `&`;
  3. `&lt;` → `<`;
  4. `&gt;` → `>`;
  5. `&quot;` → `"`;
  6. `&apos;` → `'`.
  These run on text that the XML parser has already decoded once, so a file containing
  `&amp;lt;` yields `<`, and `&amp;amp;lt;` also yields `<` (step 2 then step 3).
- Whitespace-only text is dropped by the reader; other whitespace and line breaks inside
  an entry are kept as written.
- Comments are ignored.

## 2. Registry and duplicates

- Each loaded text file becomes a "pack" for its language. The registry maps language →
  ordered list of packs.
- Packs are sorted by their package's index: core (0) first, then regular packages from
  the top of the mod list down. The order of packs from the same package is not
  defined.
- Only packs of the current language are parsed eagerly; others are parsed on first
  access and dropped again when the language changes.
- **Duplicate keys are not errors.** Within one file, across files and across packages,
  every entry with the same key and language is kept.

## 3. Lookup

Given one or more candidate keys (tried in order) for the current language:

1. Collect all entries for the first key that has at least one entry in any pack of
   that language.
2. If any collected entry is an override: keep only the override entries from the
   **first pack** (in the order of §2) that has one.
3. Pick **one at random** (non-synced RNG) from what is left.

Consequences:

- Several entries with the same key are random variants. Vanilla uses this on purpose
  (e.g. many `loadingscreentip` entries).
- A mod that redefines a vanilla key **without** `<Override>` does not replace it: the
  game randomly shows either text. With `<Override>`, the override from the
  highest-priority package (top of the list) wins, and only overrides from that one
  pack are used.

### 3.1 Missing keys and fallback

1. Look up in the current language.
2. If nothing is found and the current language is not English, look up in English
   (`TextManager.DefaultLanguage`). The English text is shown, but the string still
   counts as "not loaded" and is flagged as using the default language.
3. If nothing is found in English either: empty string, "not loaded".

Callers often add an explicit fallback (another text or a literal, commonly the key
itself or a raw name). Rule: if the primary text is not loaded, the English version of
the primary is used if one exists (default behaviour, a caller can disable it);
otherwise the fallback is used. Fallbacks can be chained.

Results are cached and recomputed when the language or the set of loaded texts changes.

### 3.2 When the random pick happens

The cache of §3.1 belongs to the text object that a piece of code holds, not to the key:

- A long-lived owner (an item prefab's name and description, a component's interaction
  message, the labels of an interface) holds one text object, so the random pick of §3
  step 3 is made the first time it is shown and then kept until the language or the set
  of loaded texts changes. The player sees the same variant for the rest of the session,
  even though the interface draws it again every frame.
- Code that creates a new text object each time (loading-screen tips, AI dialogue, chat
  and server messages) picks again each time.

Example: vanilla Russian defines `entityname.divingsuitlocker` twice with two different
wordings, and its description twice;
the hover label of a diving suit locker shows one of them and does not change while the
cursor stays on it. **UNVERIFIED** in the running game: set the language to Russian, hover
a diving suit locker on Humpback for several seconds and over several lockers; the name
must not change within one session.

Abyssal: interfaces that rebuild their texts every frame use a *pinned* lookup, one
random variant per key chosen when the text store is built for the language. The pick is
per key rather than per owning object, so two prefabs that share a name key show the same
variant where the original could pick differently for each; the set of texts shown is the
same.

## 4. Placeholders and markup inside strings

None of these are interpreted when the file is loaded; code applies them on use.

- **Variables** `[name]`, `[amount]`, `[itemname]`, …: the caller supplies
  (placeholder → value) pairs including the brackets; every occurrence is replaced,
  matching case-insensitively. Optional capitalisation mode: the value is capitalised if
  a `.` appears anywhere before the placeholder (whitespace skipped), otherwise
  lowercased; unchanged if the placeholder is at the very start or absent.
- **Composite format** `{0}`, `{1}`: a few texts are filled with .NET-style
  positional formatting; if formatting fails the raw text is used.
- **Key bindings** `[InputType]` / `[InputType.InputType]` names such as `[Use]`,
  `[InputType.Use]` (case-insensitive) are replaced by the bound key's name when the
  caller asks for it, optionally coloured.
- **Rich text** with `‖` (U+2016) delimiters: `‖color:X‖text‖end‖` (or `‖color:end‖`),
  `‖metadata:X‖`, `‖icon:X‖` (an icon-font glyph; `?` if unknown). Several settings in one
  tag are separated by `;`. Colour values use the colour parser of `xml-reading.md`
  §4.5 (e.g. `gui.orange`); `color:null` means default colour. `\r` is ignored.
  Displayed as plain text when rich parsing is off.
- **Server messages**: servers send untranslated message keys with variables so each
  client translates them into its own language. Shape: parts separated by `/`; a part
  is either a key, or `key~[var]=value~[var2]=value2` (a value starting with `§` is
  itself a text key to look up); a part `[name]=…` is translated the same way but,
  instead of being output, is stored and substituted for `[name]` in later parts;
  `[name]=duration(seconds)` stores a formatted time span. Output parts are joined with
  no separator. A variable-free part containing a space is never looked up (treated as
  player text). Keys that do not resolve are kept as written; if nothing at all
  resolved, the whole original message is shown.

## 5. Language selection

- Stored as the `language` attribute of the root `config` element in
  `config_player.xml` (e.g. `language="English"`), a language identifier.
- Default when absent: **client** → no language: at first launch the loading screen
  shows a picker with every language found in the Vanilla text files (English first,
  then the rest sorted by identifier), each shown by its `translatedname`. **Server** →
  English.
- After content is loaded, if the configured language has no text packs at all, the
  game logs an error and switches to English. Unloading a package that removes the
  current language switches to English with a warning.
- Changing the language re-parses the packs of the new language, drops the old ones and
  invalidates cached strings.

### 5.1 `Data/languageoptions.xml` is not the UI language list

This file lists the **server languages** (server browser filter, server setting), not
UI languages:

```
<options>
  <option label="中文" identifier="Chinese" mapsFrom="Simplified Chinese, Traditional Chinese" />
  ...
</options>
```

- `label`: shown name; `identifier`: server language id; `mapsFrom`: comma list of game
  language identifiers that map to this server language.
- Loading: options with duplicate identifiers are dropped (first kept), options with an
  empty label or no identifier are dropped, the rest are sorted by label.
- Mapping a game language to a server language: the option whose identifier equals it or
  whose `mapsFrom` contains it; none → English. Shipped mappings: Simplified/Traditional
  Chinese → `Chinese`, Castilian/Latinamerican Spanish → `Spanish`; the others map to
  themselves. The list also contains languages with no shipped translation (Czech,
  Danish, Dutch, Finnish, Italian, Norwegian, European Portuguese, Swedish, Ukrainian).
