# Content package hash (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. This must be bit-exact:
servers and clients compare these values, and `expectedhash` in a `filelist.xml` is
checked against it. Written in our own words from the reference; no code copied.
Verified against a real Workshop `expectedhash` (see §7).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`SV/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `S/Utils/Md5Hash.cs` (digest type, string form, whitespace-stripping text hash)
- `L/Utils/ToolBoxCore.cs` (hex encoding)
- `S/ContentManagement/ContentPackage/ContentPackage.cs` (package hash, expected-hash check, file order)
- `S/ContentManagement/ContentFile/ContentFile.cs` (default per-file hash)
- `S/ContentManagement/ContentFile/SubmarineFile.cs` (raw-byte hash for submarine files)
- `S/ContentManagement/ContentFile/HashlessFile.cs`, `OtherFile.cs`, `UIStyleFile.cs`, `ParticlesFile.cs`, `SoundsFile.cs`, `BackgroundCreaturePrefabsFile.cs`, `ServerExecutableFile.cs` (blank hashes)
- `S/ContentManagement/ContentPackageManager.cs` (merged hash of the enabled set)
- `S/Utils/SafeIO.cs` (`File.ReadAllText` wrapper: UTF-8 default)
- `S/Networking/Primitives/NetworkPeerStructs.cs` (`ServerContentPackage`)
- `SV/Networking/FileTransfer/FileSender.cs` (mod download by hash)
- `C/Screens/ModDownloadScreen.cs`, `C/Networking/ServerList/ServerInfo.cs`, `C/Screens/ServerListScreen/ServerListScreen.cs`, `C/Steam/Lobby.cs` (client-side comparisons)
- `C/Steam/Workshop.cs`, `C/ContentManagement/ContentPackage/ModProject.cs` (writing `expectedhash` on publish)
- `S/Steam/Workshop.cs` (keeping `expectedhash` on install)
- `S/GameSession/GameSession.cs`, `S/Utils/SaveUtil.cs` (saves store names, not hashes)
- .NET runtime behaviour (not game source): `File.ReadAllText(path, Encoding.UTF8)` BOM detection, `char.IsWhiteSpace`, `Encoding.UTF8.GetBytes`

## 1. Building blocks

- **Algorithm**: MD5 (RFC 1321), 16-byte digest.
- **String form**: the 16 bytes as **uppercase** hexadecimal, 2 digits per byte, in
  byte order, 32 characters, no separators (e.g. `0A1B…`).
- **Short form**: the first 7 characters of the string form (shown in UIs and logs).
- **Blank hash**: 16 zero bytes (string `000…0`, 32 zeros).

## 2. Per-file digest

Every content file entry gets a 16-byte digest when the package is read. The rule
depends on the content type (see `content-packages.md` §2.1 for names):

### 2.1 Blank (file content ignored)

Types: `Other`/`None`, `UIStyle`, `ServerExecutable`, `Particles`, `Sounds`,
`BackgroundCreaturePrefabs`. Digest = blank hash (16 zero bytes). The file is not read,
but it must still exist, or the entry is dropped (§3).

Client and server builds agree on this: the server loads some of these as `Other`
files, and the client forces them to blank too.

### 2.2 Raw bytes (submarine files)

Types: `Submarine`, `BeaconStation`, `NonPlayerSubmarine`/`EnemySubmarine`, `Outpost`,
`OutpostModule`, `Wreck`.

1. Read the whole file as bytes, unchanged (these are gzip-compressed `.sub` files).
2. Digest = MD5 of those bytes.

### 2.3 Text with whitespace removed (all other types)

Applies to every other type, including `Text` (even though texts are "not synced"),
`PluginInfo`, and dynamically loaded / plugin-defined types.

1. Read the file at its resolved path (see `content-packages.md` §4).
2. Decode it to text:
   - a byte-order mark selects the encoding and is removed: `EF BB BF` → UTF-8,
     `FF FE` → UTF-16 LE, `FE FF` → UTF-16 BE, `FF FE 00 00` → UTF-32 LE,
     `00 00 FE FF` → UTF-32 BE;
   - without a BOM the bytes are decoded as UTF-8;
   - invalid byte sequences become U+FFFD. .NET Core replaces each maximal invalid
     subsequence with one U+FFFD, the same convention as Rust's
     `String::from_utf8_lossy`. UNVERIFIED for unusual inputs; test with fixtures.
   - The XML encoding declaration is **not** consulted (a Latin-1 file declared as such
     is still decoded as UTF-8).
3. Remove every whitespace character, anywhere in the text: inside tags, attribute
   values, text content and comments. The set is .NET's whitespace set, which equals
   the Unicode `White_Space` property (what Rust's `char::is_whitespace` tests):
   U+0009–U+000D, U+0020, U+0085, U+00A0, U+1680, U+2000–U+200A, U+2028, U+2029,
   U+202F, U+205F, U+3000. Not removed: U+200B (zero-width space), U+FEFF in the middle
   of the file, other format characters.
4. Nothing else is normalised: no XML parsing, comments stay, letter case stays, entity
   references stay as written, line endings vanish only because CR and LF are
   whitespace.
5. Encode the remaining text as UTF-8 without BOM.
6. Digest = MD5 of those bytes.

Consequences: indentation, line endings (CRLF vs LF) and spaces never change the hash,
but so do spaces inside strings (`"a b"` and `"ab"` hash the same). Editing a comment
changes the hash. A file that is not valid XML still hashes fine.

## 3. Which files are included, and in what order

The package digest uses the package's *full* file list, built when `filelist.xml` is
read:

1. All top-level content file entries (direct children of the root other than
   `Dependency` and `FileGroup`), in document order.
2. Then, for each `FileGroup` in document order, its file entries in document order
   (`Conditional` children are not files). **All** groups count, whether or not their
   conditionals are currently met.

So top-level entries always come first, even if a `FileGroup` appears earlier in the
document.

Entries **left out** of the list (and therefore of the hash):

- `TraitorMissions` entries (retired type, skipped with a warning);
- entries that fail to load as a file entry: no `file` attribute, path that cannot be
  resolved (e.g. unknown `%ModDir:x%`), file not found, or an error while creating the
  entry (including any console error printed meanwhile).

Entries that appear twice are included twice. Type does not affect order.

## 4. Package digest

1. Start one MD5 computation.
2. For each file in the order of §3, feed its 16-byte digest (raw bytes, not hex).
3. If the package name is not empty, feed the UTF-8 bytes of the name. The name is the
   `name` attribute after trimming, or the first `altnames` entry if `name` is empty
   (see `content-packages.md` §1.1).
4. Feed the UTF-8 bytes of the mod version string: the `modversion` attribute exactly as
   written (not trimmed), or `1.0.0` if missing or empty.
5. Finish MD5 → 16 bytes. This is the package hash; its string form is §1.

No separators or length prefixes are added between the pieces, so name `AB` +
version `1.0` and name `A` + version `B1.0` collide. A package with zero files hashes
only name + version.

If a file digest could not be produced during step 2, the original stops adding file
digests, logs an error and goes on with steps 3–5. In practice digests are computed
up front, so this does not happen.

When the hash is computed:

- every time a package file is read (startup, rescans, reloads);
- again when submarines/item assemblies of a package are reloaded (e.g. after saving a
  sub in the editor into a local mod).

It is **not cached on disk**. The only stored copy is `expectedhash`.

## 5. `expectedhash`

- Written by the game when publishing a mod to the Workshop: it computes the hash of a
  staging copy using the **Workshop title as the name** and the **new mod version**,
  and writes it (string form, uppercase) into the published `filelist.xml`, together with
  that name and version.
- Kept on Workshop install: the installer rewrites the root attributes but copies
  `expectedhash` over.
- Any edit through the game's mod editor (adding/removing files) drops `expectedhash`
  and `installtime`.
- Check when loading a package: only if the package's `gameversion` is at least
  `1.1.0.0` (a missing `gameversion` counts as the running version) and `expectedhash`
  is not empty/whitespace. The full 32-character string form is compared
  case-insensitively with the computed one. Mismatch → fatal load error
  "Hash calculation returned <computed>, expected <expected>"; the package cannot be
  enabled (a custom core is replaced by Vanilla).

## 6. Where hashes are used

- **Multiplayer**: the server describes each enabled package to clients with name,
  mod version, the 16 raw hash bytes, UGC id, install-time offset, whether it is
  mandatory (anything other than only `Submarine` files), whether it can be downloaded
  (no `PluginInfo`), DLC app id, and whether it is Vanilla. Clients look up a local
  package by name + hash, then by hash alone. A Vanilla mismatch is an error.
  Missing packages are requested from the server by hash string, and a downloaded
  package must hash to the expected value.
- **Server list / Steam lobby**: the lobby carries the hash strings of the server's
  packages (comma-joined, escaped); clients compare them for exact string equality with
  their enabled packages to flag incompatible servers.
- **Hash comparison rule** of the digest type: two hashes are equal if their string forms
  are equal ignoring case **after cutting the longer one to the length of the shorter**.
  So a 7-character short hash equals any full hash starting with it. Parsing a hash
  string accepts 7–32 hex characters. Exact string comparisons (server list) need the
  full uppercase form.
- **Merged hash**: after every change of the enabled set, the game computes one MD5
  over the 16 raw bytes of each enabled package's hash: core first, then regular
  packages in list order. Used to notice changes of the enabled set or its order.
- **Crash reports and logs** list `name (short hash)` of enabled packages.
- **Saves do not use hashes.** A campaign save stores `selectedcontentpackagenames`:
  the names of enabled packages that have multiplayer-synced content, joined with `|`
  (a `|` inside a name is written `\|`). Loading compares by name/alt names and order.

## 7. The hash of a submarine

Two machines tell by it that they have the same submarine (`net-lobby.md` §2). It is not the hash of
the file: the unpacked XML is written the way the original's XML writer prints a document without
declaration, all whitespace is left out, and MD5 is taken over the UTF-8 text.

- An element without children and text is `<name a="…"/>`, any other has a closing tag.
- Text escapes `&`, `<`, `>`; attribute values also `"` and line breaks, tabs as character references.
- Attributes and elements keep their order; comments are not part of it.

Sources: `BarotraumaShared/SharedSource/Map/SubmarineInfo.cs` (hash), `Utils/Md5Hash.cs`.
Verified: in every live round on an original server the client found its submarine and shuttle by the
server's hash (`xtask net-play`).

## 8. Test plan notes

- **VERIFIED** (2026-12-20) against a real value: Workshop mod *DynamicEuropa*
  (id 2532991202, mod version 2.0.286, 350 files incl. `FileGroup`s, `.sub` files,
  blank-hash types and 19 paths with wrong letter case) has
  `expectedhash="4134FBBB0423CD3E40BCCA4A8FDFE831"`, and Abyssal computes exactly
  that. Regression test: `crates/abyssal-content/tests/real_install.rs`
  `mods_hash_to_their_expected_hash` (run with `ABYSSAL_TEST_MODS_DIR`).
  Still unverified: UTF-16/32 files and invalid UTF-8 (no real sample yet).
- Fixture cases to cover: BOM vs no BOM, CRLF vs LF, NBSP and U+3000 inside text,
  invalid UTF-8, a file group listed before top-level files, a missing file entry,
  blank-hash types, empty `modversion`, name taken from `altnames`.
