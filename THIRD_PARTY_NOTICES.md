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

## Box2D

The physics solver in `crates/abyssal-physics` is a Rust port of Box2D 2.3.1
(https://box2d.org), altered to behave like the Farseer Physics fork the
original game uses (`docs/specs/physics.md` §4). This is an altered version,
not the original software. Box2D is used under the zlib License:

```
Copyright (c) 2006-2013 Erin Catto http://www.gphysics.com

This software is provided 'as-is', without any express or implied
warranty.  In no event will the authors be held liable for any damages
arising from the use of this software.

Permission is granted to anyone to use this software for any purpose,
including commercial applications, and to alter it and redistribute it
freely, subject to the following restrictions:

1. The origin of this software must not be misrepresented; you must not
claim that you wrote the original software. If you use this software
in a product, an acknowledgment in the product documentation would be
appreciated but is not required.
2. Altered source versions must be plainly marked as such, and must not be
misrepresented as being the original software.
3. This notice may not be removed or altered from any source distribution.
```

The Farseer Physics Engine itself (Ms-PL) is not used; it was read only to
learn how its behaviour differs from Box2D.

## .NET runtime (sort order)

`crates/abyssal-content/src/jobs/sort.rs` reproduces the order of .NET 8's
`List<T>.Sort` (`ArraySortHelper<T>`: introspective sort with insertion sort
up to 16 entries), because the original's job skill order depends on it
(`docs/specs/character-info.md` §4.1). The .NET runtime
(https://github.com/dotnet/runtime) is used under the MIT License:

```
The MIT License (MIT)

Copyright (c) .NET Foundation and Contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
