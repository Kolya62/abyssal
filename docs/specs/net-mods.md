# Networking — the server's mods

Phase 6 (ADR 0032, ADR 0033). A server and its clients play with the same content packages in the same
order. This note says what a server tells of its packages, how a client gets the ones it lacks, what is
asked and shown, and how the player's own selection comes back. The transfer itself: `net-files.md`; the
hash: `content-hash.md`; packages: `content-packages.md`.

## Sources

- `BarotraumaServer/ServerSource/Networking/FileTransfer/ModSender.cs`, `FileSender.cs`
- `BarotraumaServer/ServerSource/Networking/Primitives/Peers/Server/ServerPeer.cs` — the list
- `BarotraumaShared/SharedSource/Networking/Primitives/NetworkPeerStructs.cs` — `ServerContentPackage`
- `BarotraumaClient/ClientSource/Screens/ModDownloadScreen.cs`
- `BarotraumaClient/ClientSource/Networking/FileTransfer/FileReceiver.cs`, `ModReceiver.cs`
- `BarotraumaClient/ClientSource/Networking/GameClient.cs` — what is read meanwhile, `OnFileReceived`
- `BarotraumaShared/SharedSource/Utils/SaveUtil.cs` — the archive
- `BarotraumaShared/SharedSource/ContentManagement/ContentFile/ContentFile.cs`, `PluginInfoFile.cs`

## 1. What the server tells

The handshake's list (`net-connection.md`, step 3) has the enabled packages, core first, then the regular
ones from the top of the mod list. Left out: packages without files; packages with nothing that has to
match (`content-packages.md` §4), unless all their files are submarines; a second package with the same
Workshop id.

Per package: name, version, hash, Workshop id (digits, or empty), DLC app id (or empty), whether it is
Vanilla, and

- **mandatory**: anything but `Submarine` files is in it;
- **may be downloaded**: it has no C# plugin (`PluginInfo`).

One more flag for the whole list: `AllowModDownloads` of the settings.

## 2. The packed mod

All files of the mod's folder, one after the other, compressed with gzip together: `i32` length of the
relative path in UTF-16 units (at most 255), the path (UTF-16 LE, `/` between folders), `i32` size, the
bytes. The same container as a save (`save-format.md` §3).

The file is called `Local_<name>.barodir.gz`, or `Workshop_<name>_<id>.barodir.gz` for a mod from the
Workshop, without characters no file name may have. The original's client takes no other ending and
unpacks into a folder of that name.

A client asks with kind 2, name and hash (`net-files.md` §1); the server looks by the hash alone and says
nothing if it does not send that package. The original packs every mod when the server starts and answers
no request before that is done; a client repeats the request as long as nothing comes.

## 3. The client's comparison

Right after the handshake, before anything of the lobby is shown. For each package of the list the client
looks among all installed packages, enabled or not: same name and hash, else same hash.

- Every mandatory package is there: enable them and go to the lobby (§5).
- Vanilla is not the same: the files of the game differ; the client leaves with an error.
- Otherwise the question of §4.

A missing package that is not mandatory does not matter: its submarines come one by one.

While mods are missing the client reads only lobby updates, pings, files and permissions. It remembers
that a round has begun or ended and does not answer the question whether it is ready. The campaign's save
is refused, and no submarine is asked for: both may turn out to be in the mods.

## 4. The question and the download

A box over the menu's background, 0.57 × 0.75 of the screen: title `ModDownloadTitle`, header
`ModDownload.Header`, a table, the question (`ModDownload.Footer`, or `ModDownloadFooterFail` if the
server sends no mods) and the buttons.

| Column (share) | Content |
|---|---|
| `name` 0.35 | the mod; red with a warning sign and `ModDownload.NotAllowedToBeDownloaded` as tip if it may not be downloaded and is no DLC; orange (239, 115, 15) for a DLC |
| `infobutton` 0.3 | with the info sign, coloured, with a tip; see below |
| `ModDownload.Server` 0.1 | the server's version |
| `ModDownload.Client` 0.1 | the version of the installed package with the same Workshop id, else 0.0.0 greyed out |
| 0.15 | a button for the Workshop page (`ModDownload.OpenOnWorkshopButton`), the DLC's page (`ModDownload.OpenSteamPage`), or disabled |

Mods that may not be downloaded come first. The second column, each key with `.Tooltip`:
`ModDownload.Dlc` (blue) for a DLC; `ModDownload.NotOnWorkshop` (yellow) without a Workshop id;
`ModDownload.AvailableOnWorkshop` (blue) if no package with this id is installed; else by comparing the
versions `ModDownload.WorkshopUpdateAvailable` (blue) if the server's is newer, `ModDownload.HashMismatch`
(yellow) if they are the same, `ModDownload.ServerOutdated` (yellow) if it is older; nothing if one of them
is no version number.

Buttons: `ModDownload.DownloadFromServer` (disabled, with a tip, if one of the missing packages may not be
downloaded) and `Cancel`, which leaves the server; only `Cancel` if the server sends no mods. The original
has another one that subscribes to the mods through a running Steam client; Abyssal has none (ADR 0032).

Behind the box, and alone once the answer is yes: a frame of 0.6 × 0.8 with the server's name, a list with
one row and bar per mod, and `Disconnect`. The mods come one after the other; the bar of the one that is
coming shows `received / size`.

## 5. Enabling

The server's core package, then its regular packages in its order, then the player's enabled packages that
have nothing that must match (they keep their order). Automatic sorting is off for this list. If that is
what is enabled already nothing happens; else the content is built anew behind the loading screen, while
the connection is kept alive.

The player's settings are not touched. Whatever the way out of the session, the content of the player's
own selection is built again before the main menu comes back.

## 6. What Abyssal does not trust

A server can send anything. Before a downloaded mod is used:

- The archive: at most 500 MiB packed (the original's limit) and 1 GiB unpacked (the same), at most
  20,000 files, at most 255 UTF-16 units per path. The limits hold while it is unpacked, not afterwards.
- A path must stay in the mod's folder and mean the same on every system: no `..`, no empty part, no root,
  no drive or `:`, no control characters, no part that ends with a dot or a space, no device name of
  Windows. One bad path refuses the mod. The container knows no links, and the folder is new.
- The manifest must be readable, the package must not contain a plugin, and its **hash must be the one the
  server told**, all 16 bytes.
- Its paths (`%ModDir%`, the game's folder, other packages) must lead into the mod, the install or an
  installed package. The original keeps rooted paths; for a downloaded package they are errors.
- **Its code never runs**: C#, Lua, WebAssembly, programs and scripts of the system. Files with such
  endings are not even written: an empty file takes their place, so that the list of files and thereby the
  hash stay right. The package is marked as downloaded (`PackageOrigin::Downloaded`), and whatever runs
  code of mods must refuse it.

The question says that code in downloaded mods does not run. If a mod that the session enables turns out
to contain some, the player is told which, and that the game may differ from the server's, and may leave.

## 7. Where downloads are kept

`downloads/mods/<name> <hash>/` in Abyssal's data folder, the name reduced to letters, digits, spaces, `-`
and `_`. The original empties its folder at every join; Abyssal keeps the mods and takes them again if
their hash is still right. Above 4 GiB the ones not used for longest go. The folder is no source of the
Mods tab: downloaded mods are for sessions only.

## 8. The server of Abyssal

It packs a mod when somebody asks for it for the first time, on a thread of its own, into a folder of its
own that is removed at the end. The files are read while they are sent. Not sent, whatever the request:
Vanilla, DLC, packages with plugins, downloaded packages, links to other places in the folder. A mod that
does not fit the limits of §6 is not sent; the log says so.

A client that is getting mods is no reason to wait with a round beyond the usual time
(`net-files.md`, `net-round-start.md`).

## Sounds

The interface's own (buttons, lists).

## Left out

Plugin settings of the server (`net-lobby.md` §9). The bulk download from the Workshop.

## Verification

- Unit tests with hand-written mods: the archive in both directions and its refusals, the comparison, the
  paths of downloaded packages, a transfer.
- `abyssal-net/tests/mods_round_install.rs`: a client without the server's mod joins, asks, gets it and
  plays a round with the same check values and items.
- `crates/abyssal/src/play/online/mods/tests.rs`: the game's own way there, over UDP with the server on its
  thread: question, download, the word about the code, the content built anew; the second time without a
  question. Measured on 2026-12-25 (Ryzen 5 5500U, build with little optimisation, Vanilla and Home & Harbor
  and a small mod): 1.0 to 1.2 s for the content; 1,180 MB while old and new are both there (1,050 MB right
  after the start), 415 MB for the session's alone.
- `abyssal-ui/tests/net_mods_install.rs`: the pictures, the bounds of the texts, the buttons.
- The original client on an Abyssal server with a small mod of its own item (2026-12-25): it shows the question with
  the mod's name and version, downloads, enables it, reaches the lobby, joins the running round and has no error in
  its console. The mod's item was not looked for on its screen.
