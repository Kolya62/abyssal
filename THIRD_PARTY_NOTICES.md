# Third-party notices

Abyssal uses the following third-party components that require notices.
Rust crate dependencies keep their own licences (see `Cargo.lock`; all are
compatible with GPL-3.0-or-later).

## FreeType

Portions of this software are copyright © The FreeType Project
(https://freetype.org). All rights reserved. FreeType is bundled (built from
source by the `freetype-sys` crate) and used under the FreeType License (FTL).

## Phosphor Icons

The launcher's icons come from Phosphor Icons (https://phosphoricons.com),
MIT License, via the `egui-phosphor` crate (MIT OR Apache-2.0).

## Fonts and art of the original game

Abyssal does not ship any fonts, images or other files of the original game.
At runtime it reads them from the user's own installation (for example the
Noto Sans fonts under `Content/Fonts/NotoSans`, which the game ships under the
SIL Open Font License).
