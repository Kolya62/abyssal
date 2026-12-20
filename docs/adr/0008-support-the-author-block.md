# ADR 0008: "Support the author" block in the main menu

Status: accepted (2026-12-20, requested by the user)

## Context

The project lead wants players to be able to support Abyssal's author with
USDT donations. The original's main menu uses its top-right corner for the
remote notification column (`docs/specs/main-menu.md` §6), which Abyssal keeps
off by default (ADR 0006), so that corner is empty.

## Decision

- The main menu shows a block in its top-right corner, where the original's
  notification column starts: anchor top-right, relative offset
  (0.004, 0.015) of the menu, width 0.24 of the menu, framed with the
  `InnerFrame` style.
- Contents, top to bottom:
  - the heading `support-title` (`SubHeadingFont`), saying that this is for
    supporting the author;
  - one row per network: a QR code of the address, then the coin and network
    (`USDT · TRON (TRC20)`, `USDT · Ethereum (ERC20)`, not translated) and the
    address (`MonospacedFont`, split into two lines);
  - the warning `support-warning` (`SmallFont`, dim): send only USDT, only
    on the network shown.
- Addresses (USDT deposit addresses of the author, checked against the QR
  codes the user supplied; the TRON address passes its base58check checksum):
  - TRON (TRC20): `TKqySMarybT6jovvQN4CBmJKCBRCM3pzsA`
  - Ethereum (ERC20): `0x90344d5ec1e91ebad797fc6c139ebf9fd56f948c`
- The QR codes are generated at runtime from the address text (byte mode,
  error correction M, quiet zone of 4 modules) with the `qrcodegen` crate
  (MIT). They are drawn as dark cells on a white square, with a whole number
  of pixels per module so phones can scan them at every resolution: the
  module size is round(screen height × 0.0037), at least 2 px.
- Clicking an address copies it to the clipboard; the address flashes and
  its tooltip (`support-copy`) says so.
- No exchange or wallet branding is shown: only the coin, the network, the
  address and the QR code.
- The block is hidden while any main-menu panel is open (panels would cover
  it partly) and shown again when the panel closes.
- If remote content is enabled and the notification column is ever built,
  the column starts below this block.

## Consequences

- The main menu differs from the original in one more area; screenshot parity
  tests mask the block like the footers.
- Changing an address means changing the constants in
  `crates/abyssal-ui/src/screens/support.rs` and this ADR; the unit test
  checks the TRON checksum and the address formats.
- One new dependency, `qrcodegen` (MIT, no dependencies of its own).
