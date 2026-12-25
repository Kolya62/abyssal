# Networking — files from the server

Phase 6 (ADR 0032, ADR 0033). How a client gets a submarine it does not have.

## Sources

- `BarotraumaShared/SharedSource/Networking/FileTransfer/FileTransfer.cs`
- `BarotraumaServer/ServerSource/Networking/FileTransfer/FileSender.cs`
- `BarotraumaClient/ClientSource/Networking/FileTransfer/FileReceiver.cs`
- `BarotraumaClient/ClientSource/Networking/GameClient.cs` — `RequestFile`, `UpdateFileTransfer`,
  `CancelFileTransfer`, `OnFileReceived`
- `BarotraumaClient/ClientSource/Screens/NetLobbyScreen.cs` — `TrySelectSub`

## 1. Messages

Kinds of files: 0 submarine, 1 campaign save, 2 packed mod.

Client → server (`FileRequest`):

```text
u8 1  want:     u8 kind, [submarine, mod: string name, string hash]
u8 2  progress: u8 transfer, i32 first missing byte, i32 offset of the last chunk seen
u8 4  cancel:   u8 transfer
```

Server → client (`FileTransfer`):

```text
u8 1  announce:     u8 transfer, u8 kind, i32 size, string file name
u8 2  data:         u8 transfer, i32 offset, u16 count, bytes
u8 3  same machine: u8 transfer, u8 kind, string path   (to the player who runs the server)
u8 4  cancel:       u8 transfer
```

Requests and cancels are reliable, announcements and data are not. Progress is unreliable and sent at
most once a second, except the last one, which says that everything is there. Data is not compressed.

## 2. The server

At most 16 transfers at once and 6 to one client; a file that is on its way to the client already is
not sent twice. Transfers of a client are numbered from 1.

1. The announcement goes out every 0.1 s until the client answers.
2. Then chunks of 1000 bytes (Abyssal's packet size less the room the original leaves), some per step
   of 1/60 s: one at first, 0.05 more with every packet, at most 10. Whenever the server has to wait
   the number falls to a quarter, at least 1.
3. With the last chunk sent it waits 1 s and goes on from the first byte the client lacks.
4. A progress message that shows more than ten chunks beyond a gap sends it back to the gap, after a
   second's wait.

It is done when the client says that it has everything.

Of submarines only the ones the lobby offers are sent, and only with `AllowFileTransfers`; mods only with
`AllowModDownloads` (`net-mods.md` §2, §8). The client list shows who is downloading.

## 3. The client

Answers an announcement with its progress (0). Refuses files above 50 MiB, mods above 500 MiB. Mods are
taken only while the client has asked for some, and written to a file as they come. Chunks that come too
early are kept (50 at most) until their turn. More data than announced ends the transfer. Data of an
unknown transfer is answered with a cancel, unless it ended less than 5 s ago.

## 4. When it asks

As soon as the lobby names a submarine or shuttle that this machine does not have (by name and hash):
once per submarine. Without file transfers on the server the player gets a message instead
(`DownloadSubLabel`, `SubNotFoundError`).

What comes is not trusted: it must unpack (to 200 MiB at most), be XML and have the **hash that was
asked for**. It is kept in Abyssal's data folder, `downloads/submarines/`, under a name made of the
submarine's name (letters, digits, spaces, `-`, `_`) and its hash, never under the name the server
gives. The folder is part of this machine's submarines from then on.

## 5. What the player sees

The bar at the bottom of the lobby (`net-lobby-screen.md` §10) with a button to stop it.

## Other kinds

Mods travel the same way: `net-mods.md`. So do campaign saves; when, and what a client accepts, is in
`net-campaign.md` §13.4.

## Sounds

None.

## Test plan

- `abyssal-net/src/files.rs`: messages; a file over a line that loses and mixes up packets; refusals.
- `abyssal-net/src/sub_list.rs`: only the right content is kept, whatever its name.
- `abyssal-net/tests/session_round_install.rs`: a client without the submarine gets it and plays.
