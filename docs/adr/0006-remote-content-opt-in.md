# ADR 0006: Remote content is opt-in

Status: accepted (2026-12-20, decided with the user)

## Context

When its main menu opens, the original downloads a notification column
(`MenuContent.xml` from `remotemainmenucontenturl`, default the game's website),
the images it references, and a global server spam list. It caches the images
inside the game folder and opens `Link` URLs from that content without asking
(`docs/specs/main-menu.md` §6). The original also has an analytics consent
option and shows its own copyright, privacy policy and analytics status in the
main menu footer.

Abyssal must not contact third-party servers without the user's consent, must
never write into the game install, and must not present itself as the original
game.

## Decision

- Remote content (notification column, its images, the global spam list) is
  **off by default**. One setting enables it; it appears in the launcher and as
  an extra row on the Gameplay tab of the in-game settings, where the original
  shows the analytics row.
- Downloaded images are cached in Abyssal's own cache folder, never in the
  install.
- URLs from remote content open only after a confirmation prompt.
- The analytics consent row is hidden; Abyssal sends no analytics.
- Main menu footer: Abyssal's version with the target game version, and
  Abyssal's disclaimer, instead of the original's version line, copyright
  lines, privacy policy link and analytics status.

## Consequences

- By default the main menu differs from the original only in the empty
  notification column and the footer texts; screenshot parity tests mask
  those areas.
- Server lists without the spam list may show spam servers the original
  would hide, unless the user enables remote content.
