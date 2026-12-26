# Third-party notices

Abyssal uses the following third-party components that require notices.
Rust crate dependencies keep their own licences (see `Cargo.lock`; all are
compatible with GPL-3.0-or-later). Every package for players has their texts in
`LICENCES-OF-CRATES.txt`, written by `cargo xtask licences`.

## .NET runtime (Linux packages)

The AppImages contain the .NET 8 runtime, unchanged, in `usr/bin/dotnet`, for C#
mods. Copyright (c) .NET Foundation and Contributors, MIT License; its own
`LICENSE.txt` and `ThirdPartyNotices.txt` are in that folder.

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

## Fortune's sweep-line Voronoi (C, C++, Java and C# ports)

`crates/abyssal-core/src/voronoi/` is a modified Rust port of the public C#
Voronoi code by Burhan Joukhadar ("Fast Voronoi Diagram in C#", CodeProject
tip 797123, 2014), which is a port of Zhenyu Pan's Java version of Shane
O'Sullivan's C++ `VoronoiDiagramGenerator`, which is based on Steven Fortune's
C sweep-line program (AT&T Bell Laboratories, 1994). The original game embeds
the same code, and seed parity needs its exact output order. Only the upstream
algorithm is ported; the original game's own additions to its copy are not.
The ported files keep these notices verbatim. The solver (`mod.rs`):

```
The author of this software is Steven Fortune.  Copyright (c) 1994 by AT&T
Bell Laboratories.
Permission to use, copy, modify, and distribute this software for any
purpose without fee is hereby granted, provided that this entire notice
is included in all copies of any software which is or includes a copy
or modification of this software and in all copies of the supporting
documentation for such software.
THIS SOFTWARE IS BEING PROVIDED "AS IS", WITHOUT ANY EXPRESS OR IMPLIED
WARRANTY.  IN PARTICULAR, NEITHER THE AUTHORS NOR AT&T MAKE ANY
REPRESENTATION OR WARRANTY OF ANY KIND CONCERNING THE MERCHANTABILITY
OF THIS SOFTWARE OR ITS FITNESS FOR ANY PARTICULAR PURPOSE.
```

```
This code was originally written by Stephan Fortune in C code.  I, Shane O'Sullivan,
have since modified it, encapsulating it in a C++ class and, fixing memory leaks and
adding accessors to the Voronoi Edges.
Permission to use, copy, modify, and distribute this software for any
purpose without fee is hereby granted, provided that this entire notice
is included in all copies of any software which is or includes a copy
or modification of this software and in all copies of the supporting
documentation for such software.
THIS SOFTWARE IS BEING PROVIDED "AS IS", WITHOUT ANY EXPRESS OR IMPLIED
WARRANTY.  IN PARTICULAR, NEITHER THE AUTHORS NOR AT&T MAKE ANY
REPRESENTATION OR WARRANTY OF ANY KIND CONCERNING THE MERCHANTABILITY
OF THIS SOFTWARE OR ITS FITNESS FOR ANY PARTICULAR PURPOSE.
```

```
Java Version by Zhenyu Pan
Permission to use, copy, modify, and distribute this software for any
purpose without fee is hereby granted, provided that this entire notice
is included in all copies of any software which is or includes a copy
or modification of this software and in all copies of the supporting
documentation for such software.
THIS SOFTWARE IS BEING PROVIDED "AS IS", WITHOUT ANY EXPRESS OR IMPLIED
WARRANTY.  IN PARTICULAR, NEITHER THE AUTHORS NOR AT&T MAKE ANY
REPRESENTATION OR WARRANTY OF ANY KIND CONCERNING THE MERCHANTABILITY
OF THIS SOFTWARE OR ITS FITNESS FOR ANY PARTICULAR PURPOSE.
```

```
C# Version by Burhan Joukhadar

Permission to use, copy, modify, and distribute this software for any
purpose without fee is hereby granted, provided that this entire notice
is included in all copies of any software which is or includes a copy
or modification of this software and in all copies of the supporting
documentation for such software.
THIS SOFTWARE IS BEING PROVIDED "AS IS", WITHOUT ANY EXPRESS OR IMPLIED
WARRANTY.  IN PARTICULAR, NEITHER THE AUTHORS NOR AT&T MAKE ANY
REPRESENTATION OR WARRANTY OF ANY KIND CONCERNING THE MERCHANTABILITY
OF THIS SOFTWARE OR ITS FITNESS FOR ANY PARTICULAR PURPOSE.
```

The element types (`elements.rs`) carry the Joukhadar notice above and this
BSD-2-Clause notice:

```
  Copyright 2011 James Humphreys. All rights reserved.

Redistribution and use in source and binary forms, with or without modification, are
permitted provided that the following conditions are met:

   1. Redistributions of source code must retain the above copyright notice, this list of
      conditions and the following disclaimer.

   2. Redistributions in binary form must reproduce the above copyright notice, this list
      of conditions and the following disclaimer in the documentation and/or other materials
      provided with the distribution.

THIS SOFTWARE IS PROVIDED BY James Humphreys ``AS IS'' AND ANY EXPRESS OR IMPLIED
WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND
FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL <COPYRIGHT HOLDER> OR
CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR
CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON
ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING
NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF
ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

The views and conclusions contained in the software and documentation are those of the
authors and should not be interpreted as representing official policies, either expressed
or implied, of James Humphreys.
```

The sort of the sites reuses the .NET introsort reproduction of
`crates/abyssal-core/src/dotnet_sort.rs` (MIT, see above).


## Tracy profiler client (only in builds with the `tracy` feature)

The optional `tracing-tracy` / `tracy-client` crates (MIT OR Apache-2.0) bundle the Tracy
profiler client by Bartosz Taudul, licensed under the 3-clause BSD licence
(https://github.com/wolfpld/tracy/blob/master/LICENSE). Builds for players do not enable it.

## Video playback (`crates/abyssal-video`, docs/adr/0022-video-playback.md)

`opus-pure` is also used, unmodified, for voice chat (`crates/abyssal-audio`, `crates/abyssal-net`).

The video player uses these pure-Rust crates, unmodified, as dependencies:
`matroska-demuxer` (MIT OR Apache-2.0 OR Zlib), `rusty_vp9` (Apache-2.0),
`vp8-decoder` ((MIT OR Apache-2.0) AND BSD-3-Clause) and `opus-pure`
(BSD-3-Clause). The BSD-3-Clause parts require these notices.

### vp8-decoder (port of the RFC 6386 reference decoder)

`vp8-decoder` is Copyright (c) 2026 Alakazam Labs (MIT or Apache-2.0); its
decoder is a port of the reference decoder of RFC 6386, Section 20, under this
licence:

    Copyright (c) 2010, 2011, Google Inc.  All rights reserved.

    Redistribution and use in source and binary forms, with or without
    modification, are permitted provided that the following conditions
    are met:

    o  Redistributions of source code must retain the above copyright
       notice, this list of conditions and the following disclaimer.

    o  Redistributions in binary form must reproduce the above copyright
       notice, this list of conditions and the following disclaimer in
       the documentation and/or other materials provided with the
       distribution.

    o  Neither the name of Google nor the names of its contributors may
       be used to endorse or promote products derived from this software
       without specific prior written permission.

    THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
    "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
    LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
    A PARTICULAR PURPOSE ARE DISCLAIMED.  IN NO EVENT SHALL THE COPYRIGHT
    HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT,
    INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING,
    BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS
    OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED
    AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT
    LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY
    WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE
    POSSIBILITY OF SUCH DAMAGE.

### opus-pure (Rust port of libopus)

    Copyright 2026 Stephen Berry

    Copyright 2026 restsend.com

    Copyright 2001-2023 Xiph.Org, Skype Limited, Octasic,
                        Jean-Marc Valin, Timothy B. Terriberry,
                        CSIRO, Gregory Maxwell, Mark Borgerding,
                        Erik de Castro Lopo, Mozilla, Amazon

    Redistribution and use in source and binary forms, with or without
    modification, are permitted provided that the following conditions
    are met:

    - Redistributions of source code must retain the above copyright
    notice, this list of conditions and the following disclaimer.

    - Redistributions in binary form must reproduce the above copyright
    notice, this list of conditions and the following disclaimer in the
    documentation and/or other materials provided with the distribution.

    - Neither the name of Internet Society, IETF or IETF Trust, nor the
    names of specific contributors, may be used to endorse or promote
    products derived from this software without specific prior written
    permission.

    THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
    ``AS IS'' AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
    LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
    A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER
    OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL,
    EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO,
    PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR
    PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF
    LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING
    NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
    SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

Opus is subject to the royalty-free patent licences of the Xiph.Org
Foundation (https://datatracker.ietf.org/ipr/1524/), Microsoft Corporation
(https://datatracker.ietf.org/ipr/1914/) and Broadcom Corporation
(https://datatracker.ietf.org/ipr/1526/).

The test videos under `crates/abyssal-video/tests/fixtures/` are our own,
generated from FFmpeg's synthetic `testsrc2`/`sine` sources by
`generate.sh` there; they contain nothing from the original game.

## SMAA

The optional anti-aliasing uses the `smaa` crate (Copyright (c) 2018 Jonathan
Behrens, MIT License), which contains SMAA: Enhanced Subpixel Morphological
Antialiasing (http://www.iryoku.com/smaa/) with its lookup textures:

```
Copyright (C) 2013 Jorge Jimenez (jorge@iryoku.com)
Copyright (C) 2013 Jose I. Echevarria (joseignacioechevarria@gmail.com)
Copyright (C) 2013 Belen Masia (bmasia@unizar.es)
Copyright (C) 2013 Fernando Navarro (fernandn@microsoft.com)
Copyright (C) 2013 Diego Gutierrez (diegog@unizar.es)

Permission is hereby granted, free of charge, to any person obtaining a copy
this software and associated documentation files (the "Software"), to deal in
the Software without restriction, including without limitation the rights to
use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software is furnished to do so,
subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software. As clarification, there is no
requirement that the copyright notice and permission be included in binary
distributions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS
FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER
IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

## Lidgren.Network

Abyssal's networking (`crates/abyssal-net`) reproduces the wire format of the
Lidgren.Network 2012 library that the original game uses, so the two interoperate
(`docs/specs/net-bitstream.md`, `docs/adr/0032-...`). The bit-packing helpers are a
close port of `NetBitWriter`; the rest is our own design. Lidgren.Network is used
under the MIT License:

```
Copyright (c) 2010 Michael Lidgren

Permission is hereby granted, free of charge, to any person obtaining a copy of this software
and associated documentation files (the "Software"), to deal in the Software without
restriction, including without limitation the rights to use, copy, modify, merge, publish,
distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom
the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or
substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED,
INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR
PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE
LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT,
TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE
USE OR OTHER DEALINGS IN THE SOFTWARE.
```

## Libraries for C# mods (`compat/`, docs/adr/0037-how-csharp-mods-run.md)

The C# side for mods is built with these libraries, and they are given out beside it, unchanged. C# mods call the first and
refer to the last by name.

- **HarmonyX** 2.16.0 (https://github.com/BepInEx/HarmonyX), MIT, Copyright (c) 2020 BepInEx; it contains Harmony by Andreas Pardeike, MIT.
- **MonoMod** (`MonoMod.Backports`, `Core`, `ILHelpers`, `RuntimeDetour`, `Utils`; https://github.com/MonoMod/MonoMod), MIT, Copyright (c) 0x0ade, DaNike.
  `MonoMod.Core` contains **iced** (https://github.com/icedland/iced), MIT, Copyright (C) 2018-present iced project and contributors.
- **Mono.Cecil** 0.11.6 (https://github.com/jbevain/cecil), MIT, Copyright (c) 2008-2015 Jb Evain, Copyright (c) 2008-2011 Novell, Inc.
- **MoonSharp** 2.0.0 (https://www.moonsharp.org), BSD 3-Clause, Copyright (c) 2014-2016, Marco Mastropaolo.

The MIT License of the first three:

```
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

The licence of MoonSharp:

```
Copyright (c) 2014-2016, Marco Mastropaolo
All rights reserved.

Parts of the string library are based on the KopiLua project (https://github.com/NLua/KopiLua)
Copyright (c) 2012 LoDC

Visual Studio Code debugger code is based on code from Microsoft vscode-mono-debug project (https://github.com/Microsoft/vscode-mono-debug).
Copyright (c) Microsoft Corporation - released under MIT license.

Remote Debugger icons are from the Eclipse project (https://www.eclipse.org/).
Copyright of The Eclipse Foundation

The MoonSharp icon is (c) Isaac, 2014-2015

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

* Redistributions of source code must retain the above copyright notice, this
  list of conditions and the following disclaimer.

* Redistributions in binary form must reproduce the above copyright notice,
  this list of conditions and the following disclaimer in the documentation
  and/or other materials provided with the distribution.

* Neither the name of the {organization} nor the names of its
  contributors may be used to endorse or promote products derived from
  this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

LuaCs for Barotrauma has no licence: nothing of it is part of Abyssal. The names of its services in `compat/` are what mods refer to.

## Facepunch.Steamworks (nothing used)

The reference source contains a copy of Facepunch.Steamworks
(`Libraries/Facepunch.Steamworks`, 2.4.1). A project file names the MIT License, but the
folder has no licence file. `crates/abyssal-steam` therefore contains no code from it: it
was only read for facts about Steam's flat C interface (names and parameters of exported
functions, numbers and layouts of callbacks). Nothing of Valve's Steamworks SDK is part of
Abyssal either; the library is loaded from the player's own installation.
