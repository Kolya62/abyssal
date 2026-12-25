# Networking — struct serializer (`[NetworkSerialize]`) and header enums

Phase 6 note (ADR 0032). The original declares most small network messages as structs marked
`[NetworkSerialize]` (`INetSerializableStruct`) and serializes them by reflection. Abyssal
reproduces the layout so the bytes match. Also the fixed header/segment enums.

## Sources

- `Barotrauma/BarotraumaShared/SharedSource/Networking/INetSerializableStruct.cs`
  (`NetworkSerialize`, `NetSerializableProperties`, `INetSerializableStruct`).
- `Barotrauma/BarotraumaShared/SharedSource/NetStructBitField.cs`
  (`WriteOnlyBitField`, `ReadOnlyBitField`).
- `Barotrauma/BarotraumaShared/SharedSource/Networking/NetworkMember.cs`
  (`ClientPacketHeader`, `ServerPacketHeader`, `ClientNetSegment`, `ServerNetSegment`,
  `DisconnectReason`).
- `Libraries/BarotraumaLibs/BarotraumaCore/Networking/Primitives/NetworkEnums.cs`
  (`DeliveryMethod`, `ConnectionInitialization`, `PacketHeader`).
- `.../Networking/Primitives/NetworkPeerStructs.cs` (`PeerPacketHeaders`, …).

## The bit field (`NetStructBitField.cs`)

A `[NetworkSerialize]` message keeps two streams while serializing: a **bit field** and a
**main message**. Booleans, enums, ranged ints/floats and array lengths go to the bit field;
everything else (byte, u16/i16, u32/i32, u64/i64, f32/f64, string, colour, raw bytes) goes to
the main message as in `net-bitstream.md`.

The bit field packs **7 booleans per byte** (bits 0..6, LSB-first); **bit 7 is reserved**. When
flushed, if it is empty it emits one zero byte, then sets bit 7 of the **last** byte as an end
marker, and writes every byte to the message (whole bytes). The reader reads bytes until it
finds one with bit 7 set — that is the self-delimiting length.

- `write_integer(value, min, max)`: `n = bits_to_hold((max - min) as u32)` booleans of
  `(value - min) as u32`, LSB-first.
- `write_float(value, min, max, n)`: `n` booleans of `((2^n - 1) * (value - min) / (max - min))`.
- Reading mirrors it.

## Message layout

`Write(msg)` of a top-level struct: build the bit field and the main message by walking the
fields in order; then write **the bit field first**, then append the main-message bytes. So on
the wire: `[bit-field bytes (end-marker-delimited)] [main bytes]`.

A **nested** `INetSerializableStruct` shares the parent's one bit field and main message (it
does not start its own). Only the top-level read/write creates and flushes the bit field.

## Field order

Fields are serialized in declaration order. (The original orders by `[CallerLineNumber]` when
every member has its own `[NetworkSerialize]`; with the attribute on the struct it is
properties-then-fields in reflection order, which for these structs is declaration order.
Abyssal declares the Rust fields in the same order and serializes top to bottom.)

## Type encodings in a struct

| Field type | Where | Encoding |
|---|---|---|
| `bool` | bit field | 1 bit. |
| `byte`/`u16`/`i16`/`u32`/`u64`/`i64`/`f32`/`f64`/`string`/`Identifier` | main | as `net-bitstream.md`. |
| `i32` | main, or bit field if `[Min/MaxValueInt]` set | ranged into the bit field when ranged, else 32-bit LE. |
| `f32` | main, or bit field if `[Min/MaxValueFloat]` set | ranged `NumberOfBits` (default 8) into the bit field when ranged, else 32-bit. |
| enum (plain) | bit field | `write_integer(value, min, max)` where min/max = least/greatest enum value. Read maps the int back to the member. |
| enum `[Flags]` | bit field | `write_integer(raw, min, max)`; read keeps the raw int (no member lookup). |
| `Option<T>`/`Nullable<T>` | bit field bool + T | 1 bit "has value", then T if present. |
| array / `ImmutableArray<T>` | bit field len + items | `write_integer(count, 0, ArrayMaxSize)` (default `u16::MAX`), then each item. |
| `Color` | main | 3 bytes, or 4 if `IncludeColorAlpha`. |
| `Vector2` | main/bit field | two `f32` (each ranged iff the attribute is). |

## Header / segment enums

`ClientPacketHeader` (0..=28) and `ServerPacketHeader` (0..=33) are the first byte of a game
message and are written as a **plain `u8`**, not through the bit field. Values and order are fixed
by the enum declarations.

`ClientNetSegment` (0..=5) and `ServerNetSegment` (0..=6) are **not** plain bytes: each is the
identifier of a `Segment<T>` inside a segment table (below), so it is a ranged enum in the bit
field (3 bits each).

## Segment tables (`SegmentTable.cs`)

An in-game / lobby update message is a list of segments delimited by a **segment table**, so a
truncated or mismatched message fails obviously instead of reading garbage. Layout, from the point
where the table begins:

```text
[TablePointer: i32]      bit offset from here to the table (back-patched at the end)
[segment data ...]       the segments' contents, back to back, not necessarily byte-aligned
[NumberOfSegments: u16]
[(Identifier: T, Pointer: i32) ...]   each a [NetworkSerialize] Segment<T>; Pointer is a bit
                                      offset from the TablePointer location
```

The writer reserves the `TablePointer`, records each segment's start offset as it goes, then writes
the table and back-patches the pointer. The reader follows the pointer to the table, reads the
entries, and derives each segment's bit range from consecutive pointers (the last runs to the
table). `Segment<T>` serializes as a normal struct: `Identifier` (enum → bit field) then `Pointer`
(i32 → main message).

Transport-level enums used inside `PeerPacketHeaders` (a `[NetworkSerialize]` struct, so bit
field): `DeliveryMethod` {Unreliable=0, Reliable=1}; `ConnectionInitialization`
{Success=0, AuthInfoAndVersion=1, ContentPackageOrder=2, Password=3, ConnectionStarted=4};
`PacketHeader` `[Flags]` {None=0, IsCompressed=1, IsConnectionInitializationStep=2,
IsDisconnectMessage=4, IsServerMessage=8, IsHeartbeatMessage=16, IsDataFragment=32,
IsDoSProtectionMessage=64}; `DisconnectReason` (0..=22). Enum range → bit count:
`DeliveryMethod` 1 bit, `ConnectionInitialization` 3 bits, `PacketHeader` 7 bits,
`DisconnectReason` 5 bits.

`PeerPacketHeaders` = `DeliveryMethod`, `PacketHeader`, `Option<ConnectionInitialization>` — all
in the bit field; its main message is empty. So the whole thing is the bit-field bytes.

## Decisions

- Plain enums are reproduced as Rust enums with explicit discriminants matching the C# values,
  with `MIN`/`MAX` for the ranged encoding; an int that matches no member is `NetError::Malformed`
  (the original throws, caught as malformed).
- Flags enums are a `u32`-backed newtype with the flag constants; the raw value round-trips.

## Test plan

Own unit tests: the bit field packs 7 bools per byte and sets the end marker on the last byte;
`write_integer`/`read_integer` and `write_float` over several ranges; a struct with a bool, an
enum, an `Option` present/absent and a string packs as `[bit-field][main]` and round-trips;
`PeerPacketHeaders` round-trips for each delivery/header/initialization combination and matches a
hand-computed byte layout; an out-of-range enum int is malformed. Byte parity against the
original's serializer comes with recorded traffic (ADR 0032).

## Implementation status (Abyssal)

Implemented 2026-12-24: `crates/abyssal-net/src/netstruct.rs` (`BitFieldWriter`,
`BitFieldReader`, `NetWrite`, `NetRead`, `NetEnum`), `src/headers.rs` (the enums + flags),
`src/peer.rs` (`PeerPacketHeaders`), `src/segment_table.rs` (`SegmentTableWriter`,
`read_segment_table`), `src/structs.rs` (the connection-handshake structs — see
`net-connection.md`). Nested-struct sharing, arrays, options and the segment table are tested with
hand-written round-trips. Byte parity against recorded original traffic is still to come
(ADR 0032).
