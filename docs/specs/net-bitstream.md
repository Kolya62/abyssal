# Networking — bit stream (`ReadBits` / `WriteBits`)

Phase 6 note (short, with a message/encoding table), as agreed for networking
(ADR 0032). The bit stream is the base of every network message: the original packs
fields at bit level and Abyssal must produce byte-for-byte identical buffers.

## Sources

- `Barotrauma/BarotraumaShared/SharedSource/Networking/Primitives/Message/Message.cs`
  (`MsgWriter`, `MsgReader`, `WriteOnlyMessage`, `ReadOnlyMessage`, `ReadWriteMessage`,
  `MsgConstants`).
- `Barotrauma/BarotraumaShared/SharedSource/Networking/Primitives/Message/IWriteMessage.cs`,
  `IReadMessage.cs`.
- `Libraries/Lidgren.Network/NetBitWriter.cs` (`ReadByte`, `WriteByte`, `ReadBytes`,
  `WriteBytes`, `ReadUInt16/32/64`, `WriteUInt16/32/64`), MIT.
- `Libraries/Lidgren.Network/NetUtility.cs` (`BitsToHoldUInt`).

## Bit order (the one rule everything rests on)

Bits are packed **LSB-first within each byte**: the first bit written goes to bit 0 (the
least-significant bit) of byte 0. Multi-byte integers are **little-endian** (low byte
first), each byte packed LSB-first. So writing value `v` in `n` bits is exactly: for
`i` in `0..n`, put bit `(v >> i) & 1` at the current position, then advance one bit.
Reading reverses it. This reproduces Lidgren's `WriteByte`/`ReadByte` and the
`WriteUInt16/32/64` little-endian chunking without copying their masking code.

Writing clears the target bit before setting it (so a seek-back rewrite, used to backfill
lengths, matches); on a zeroed, forward-only buffer that is the same as OR-ing.

## Encodings

| Method | Wire format |
|---|---|
| `write_bool` / `read_bool` | 1 bit (0/1). |
| `write_byte` | 8 bits. |
| `write_u16 / i16` | 16 bits LE. `i16` reinterpreted as `u16`. |
| `write_u32 / i32` | 32 bits LE. |
| `write_u64 / i64` | 64 bits LE (low 32 then high 32). |
| `write_f32` | the IEEE-754 bits as 32 bits LE (`f32::to_bits`). |
| `write_f64` | the IEEE-754 bits as 64 bits LE (`f64::to_bits`). |
| `write_var_u32` | base-128: 7 bits per byte, low group first, high bit = "more follows". Each group is written as a full byte (8 bits). |
| `write_string` | `write_var_u32(utf8.len())` then the UTF-8 bytes. Empty/`None` → length 0, no bytes. |
| `write_color_rgb` | 3 bytes R, G, B. |
| `write_color_rgba` | 4 bytes R, G, B, A. |
| `write_ranged_i32(v, min, max)` | `n = bits_to_hold(max - min as u32)` bits of `(v - min) as u32` (not clamped; low `n` bits). |
| `write_ranged_f32(v, min, max, n)` | `n` bits of `((2^n - 1) * (v - min) / (max - min)) as u32`. |
| `write_bytes(&[u8])` | each byte as 8 bits (so a byte-aligned write is a block copy). |
| `write_pad_bits` / `read_pad_bits` | advance to the next byte boundary. |

`read_ranged_f32(min, max, n)` reads `n` bits as an integer `i` in `0..=2^n-1` and returns
`min + (max - min) * i / (2^n - 1)`. `read_var_u32` stops at the first byte with the high
bit clear (and at end of buffer).

`bits_to_hold(x)` = number of bits to hold the value `x`: `1` for `x` in `{0, 1}`, then
`1 + floor(log2(x))`. (Lidgren `BitsToHoldUInt`: start at 1, shift right until zero.)

## Buffer / message

- `MTU = 1170`, `CompressionThreshold = 1000`, `MaxDecompressedSize = 10 MiB`,
  `DecompressionChunkSize = 8192` (`MsgConstants`). The reader rejects a read that runs
  past the end of the buffer as **malformed data** (so an over-short message cannot cause a
  panic); this maps to a `NetError::Malformed`, never a Rust panic.
- `prepare_for_sending(compress)`: a buffer longer than `CompressionThreshold` bytes is
  raw-DEFLATE compressed; if compression does not shrink it, it is sent uncompressed. A
  received compressed buffer is inflated in bounded chunks up to `MaxDecompressedSize`.
  **Deferred**: compression is added with the transport that needs it; the bit stream alone
  does not compress. (Raw DEFLATE = `flate2` `deflate`/`inflate`, not zlib-wrapped.)

## Decisions

- `write_ranged_i32` reproduces the original's lack of clamping on write (the caller is
  trusted to pass `min <= v <= max`); the reader never reads more than `n` bits.
- Floats are stored as their raw IEEE bits in little-endian, matching the original on a
  little-endian host (the only hosts Abyssal targets).

## Test plan

Unit tests (own, no install): round-trip of every type; exact byte output for hand-computed
cases (bool packing across a byte boundary, `var_u32` of `0`, `127`, `128`, `16384`,
`u32::MAX`; `ranged_i32` bit counts for several ranges; a string with multibyte UTF-8;
mixed sub-byte then byte-aligned reads; `pad_bits`); `bits_to_hold` table; malformed read
past the end returns `Err`, not a panic. Byte parity against the original's serializer comes
with the message types that use the stream (recorded-traffic / probe, ADR 0032).

## Implementation status (Abyssal)

Implemented 2026-12-24: `crates/abyssal-net/src/bitstream.rs` (`BitWriter`, `BitReader`),
`error.rs` (`NetError`). Compression and `prepare_for_sending` deferred to the transport
step. Message types, transports and the connection layer are not written yet.
