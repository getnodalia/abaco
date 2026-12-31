# Attribution

Every asset in this repository, with its author, source and licence. Code is `MIT OR Apache-2.0`
(`LICENSE-MIT`, `LICENSE-APACHE`); third-party Rust crates keep their own licences.

| Path | What | Author | Source | Licence |
|---|---|---|---|---|
| `assets/icons/abaco-portrait-1024.png`, `assets/icons/abaco*.svg`, `assets/icons/abaco-1024.png` | App icon artwork: Carl Friedrich Gauss (1777–1855): the face in flat shapes; his bell curve runs along the cap. Drawn in code by Nodalia | Nodalia | made with nodalia-design `packages/app-icon` | `MIT OR Apache-2.0` |
| `assets/icons/hicolor/*/apps/dev.danielmiguelt.Abaco.*` | App icon at each size, on the Colloid application grid | Nodalia | made from the artwork above with nodalia-design `packages/app-icon` | `MIT OR Apache-2.0` |
| `assets/app-icon/abaco.ico`, `assets/app-icon/abaco.icns` | The same icon packed for Windows and macOS installers by `cargo run -p abaco-app --example icons -- assets/app-icon` (or `packaging/icons.sh`); the PNGs are embedded as they are | Nodalia | Generated from `assets/icons/` | `MIT OR Apache-2.0` |
| `packaging/macos/dmg/background.svg`, `packaging/macos/dmg/background.tiff` | The window shown when the macOS DMG opens: Nodalia islands, a counting frame and a sum, in Ábaco's colour. The text is outlined from Sora (see below) | Ábaco contributors | Original work, written by `packaging/macos/dmg/draw_background_abaco.py` on the layout of nodalia-design's `tools/dmg-background` | `MIT OR Apache-2.0`; the outlined letter shapes come from Sora, `OFL-1.1` |
| `packaging/macos/dmg/dmg-layout.DS_Store` | Finder's view settings for that window (sizes and positions only), written by `packaging/macos/dmg/generate.py` | Ábaco contributors | Original work | `MIT OR Apache-2.0` |
| `docs/images/abaco-document-light.png` | README screenshot: a maths document (a cantilever beam with units), light theme | Nodalia contributors | Screenshot of the running app on an original sample document, taken for this README | `MIT OR Apache-2.0`; no third-party content |
| `docs/images/abaco-document-dark.png` | README screenshot: the same document, dark theme | Nodalia contributors | Screenshot of the running app on an original sample document, taken for this README | `MIT OR Apache-2.0`; no third-party content |
| `docs/images/abaco-script-dark.png` | README screenshot: the Ábaco Script workspace with a damped-oscillation plot, dark theme | Nodalia contributors | Screenshot of the running app on an original sample document, taken for this README | `MIT OR Apache-2.0`; no third-party content |
| `docs/images/abaco-blocks-dark.png` | README screenshot: the block-diagram workspace with a servo model, dark theme | Nodalia contributors | Screenshot of the running app on an original sample document, taken for this README | `MIT OR Apache-2.0`; no third-party content |
| `docs/images/abaco-notebook-dark.png` | README screenshot: the notebook workspace with an original pendulum notebook and its sliders, dark theme | Nodalia contributors | Screenshot of the running app on an original sample notebook, taken for this README | `MIT OR Apache-2.0`; no third-party content |
| `docs/images/abaco-notebook-light.png` | README screenshot: the same notebook, light theme | Nodalia contributors | Screenshot of the running app on an original sample notebook, taken for this README | `MIT OR Apache-2.0`; no third-party content |
| `docs/images/abaco-blocks-light.png` | README screenshot: the block-diagram workspace with a servo model, light theme | Nodalia contributors | Screenshot of the running app on an original sample document, taken for this README | `MIT OR Apache-2.0`; no third-party content |
| `docs/images/abaco-6dof-dark.png` | README screenshot: a 6-DOF rigid body in the block workspace (`examples/rigid-body-pitch.json`), dark theme | Nodalia contributors | Screenshot of the running app on an original sample model, taken for this README | `MIT OR Apache-2.0`; no third-party content |
| `docs/images/abaco-6dof-light.png` | README screenshot: the same 6-DOF model, light theme | Nodalia contributors | Screenshot of the running app on an original sample model, taken for this README | `MIT OR Apache-2.0`; no third-party content |
| `docs/images/abaco-orbit-dark.png` | README screenshot: a 3-D orbit with a wireframe Earth (`examples/orbit-3d.m`) in the script workspace, dark theme | Nodalia contributors | Screenshot of the running app on an original sample script, taken for this README | `MIT OR Apache-2.0`; no third-party content |
| `docs/images/abaco-orbit-light.png` | README screenshot: the same orbit figure, light theme | Nodalia contributors | Screenshot of the running app on an original sample script, taken for this README | `MIT OR Apache-2.0`; no third-party content |
| `docs/images/abaco-sgp4-dark.png` | Documentation screenshot: an SGP4 orbit around a wireframe Earth (`examples/satellite-tle.m`), dark theme | Nodalia contributors | Screenshot of the running app on an original sample script, taken for this documentation | `MIT OR Apache-2.0`; no third-party content |
| `docs/images/abaco-sgp4-light.png` | Documentation screenshot: the same SGP4 figure, light theme | Nodalia contributors | Screenshot of the running app on an original sample script, taken for this documentation | `MIT OR Apache-2.0`; no third-party content |
| `docs/images/abaco-porkchop-dark.png` | Documentation screenshot: the Earth to Mars departure-energy map (`examples/porkchop-earth-mars.m`), dark theme | Nodalia contributors | Screenshot of the running app on an original sample script, taken for this documentation | `MIT OR Apache-2.0`; no third-party content |
| `docs/images/abaco-porkchop-light.png` | Documentation screenshot: the Earth to Mars departure-energy map (`examples/porkchop-earth-mars.m`), light theme | Nodalia contributors | Screenshot of the running app on an original sample script, taken for this documentation | `MIT OR Apache-2.0`; no third-party content |
| `docs/images/abaco-sdp4-dark.png` | Documentation screenshot: a Molniya-type orbit propagated with SDP4 (`examples/molniya-sdp4.m`), dark theme | Nodalia contributors | Screenshot of the running app on an original sample script, taken for this documentation | `MIT OR Apache-2.0`; no third-party content |
| `docs/images/abaco-attitude-dark.png` | Documentation screenshot: a PD attitude slew in the block workspace (`examples/attitude-slew.json`), dark theme | Nodalia contributors | Screenshot of the running app on an original sample model, taken for this documentation | `MIT OR Apache-2.0`; no third-party content |
| `docs/images/abaco-attitude-light.png` | Documentation screenshot: the same attitude slew, light theme | Nodalia contributors | Screenshot of the running app on an original sample model, taken for this documentation | `MIT OR Apache-2.0`; no third-party content |
| `docs/images/abaco-globe-dark.png` | Documentation screenshot: the Earth as a parametric surface with an orbit (`examples/earth-globe.m`), dark theme | Nodalia contributors | Screenshot of the running app on an original sample script, taken for this documentation | `MIT OR Apache-2.0`; no third-party content |
| `docs/images/abaco-globe-light.png` | Documentation screenshot: the same globe figure, light theme | Nodalia contributors | Screenshot of the running app on an original sample script, taken for this documentation | `MIT OR Apache-2.0`; no third-party content |
| `docs/images/abaco-sdp4-light.png` | Documentation screenshot: the same SDP4 figure, light theme | Nodalia contributors | Screenshot of the running app on an original sample script, taken for this documentation | `MIT OR Apache-2.0`; no third-party content |
| `docs/images/abaco-lambert-dark.png` | README screenshot: one-revolution Lambert transfers, both branches (`examples/lambert-multirev.m`), dark theme | Nodalia contributors | Screenshot of the running app on an original sample script, taken for this documentation | `MIT OR Apache-2.0`; no third-party content |
| `docs/images/abaco-lambert-light.png` | README screenshot: the same figure, light theme | Nodalia contributors | Screenshot of the running app on an original sample script, taken for this documentation | `MIT OR Apache-2.0`; no third-party content |
| `assets/splash/abaco.jpg` | Loading banner background: *Melencolia I* (1514), a detail with the polyhedron and the magic square, 1280 px wide. SHA-256 `bb7788cfd52e658e21d377a1e13c8ca75e07235cc6cc18ca171e9e67fbf08dc8` | Albrecht Dürer | [The Metropolitan Museum of Art, object 336228](https://www.metmuseum.org/art/collection/search/336228) | CC0-1.0 (The Met Open Access; public domain) |

Sora is by the Sora Project Authors, [OFL-1.1](https://openfontlicense.org), taken from
[nodalia-design](https://github.com/getnodalia/nodalia-design) (`packages/fonts/sora`). Only its
letter outlines appear, inside the DMG background; no font file is committed or shipped.

Plots in the notebook use the Okabe–Ito colour-blind-safe palette (Masataka Okabe and Kei Ito),
published as a set of seven colour values; no file is bundled.

No other asset files are committed. Interface icons, colours and the window controls are drawn by
`nodalia-theme`, from [nodalia-design](https://github.com/getnodalia/nodalia-design) (MIT).
Interface text uses Nodalia Arco Técnica, and values Nodalia Arco Mono, both by Nodalia contributors
([OFL-1.1](https://openfontlicense.org), inside `nodalia-theme`), with egui's default fonts behind
them (Ubuntu Light, Hack, Noto Emoji and emoji-icon-font, under their own open licences, inside the
`epaint` crate).

## Nodalia Arco 1.250, Arco Mono 1.320

Interface typefaces by The Nodalia Project Authors. [Foundation](https://github.com/getnodalia/foundation/tree/0c41421d1a217f16a18f9a32880b49d112cf9420/fonts) supplies the static UI and monospace fonts under SIL OFL 1.1. Include the following licence with redistributed application assets.

Copyright 2026 The Nodalia Project Authors (https://github.com/getnodalia/foundation)

This Font Software is licensed under the SIL Open Font License, Version 1.1.
This license is copied below, and is also available with a FAQ at:
http://scripts.sil.org/OFL

-----------------------------------------------------------
SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007
-----------------------------------------------------------

PREAMBLE
The goals of the Open Font License (OFL) are to stimulate worldwide
development of collaborative font projects, to support the font creation
efforts of academic and linguistic communities, and to provide a free and
open framework in which fonts may be shared and improved in partnership
with others.

The OFL allows the licensed fonts to be used, studied, modified and
redistributed freely as long as they are not sold by themselves. The
fonts, including any derivative works, can be bundled, embedded,
redistributed and/or sold with any software provided that any reserved
names are not used by derivative works. The fonts and derivatives,
however, cannot be released under any other type of license. The
requirement for fonts to remain under this license does not apply
to any document created using the fonts or their derivatives.

DEFINITIONS
"Font Software" refers to the set of files released by the Copyright
Holder(s) under this license and clearly marked as such. This may
include source files, build scripts and documentation.

"Reserved Font Name" refers to any names specified as such after the
copyright statement(s).

"Original Version" refers to the collection of Font Software components as
distributed by the Copyright Holder(s).

"Modified Version" refers to any derivative made by adding to, deleting,
or substituting -- in part or in whole -- any of the components of the
Original Version, by changing formats or by porting the Font Software to a
new environment.

"Author" refers to any designer, engineer, programmer, technical
writer or other person who contributed to the Font Software.

PERMISSION AND CONDITIONS
Permission is hereby granted, free of charge, to any person obtaining
a copy of the Font Software, to use, study, copy, merge, embed, modify,
redistribute, and sell modified and unmodified copies of the Font
Software, subject to the following conditions:

1) Neither the Font Software nor any of its individual components,
in Original or Modified Versions, may be sold by itself.

2) Original or Modified Versions of the Font Software may be bundled,
redistributed and/or sold with any software, provided that each copy
contains the above copyright notice and this license. These can be
included either as stand-alone text files, human-readable headers or
in the appropriate machine-readable metadata fields within text or
binary files as long as those fields can be easily viewed by the user.

3) No Modified Version of the Font Software may use the Reserved Font
Name(s) unless explicit written permission is granted by the corresponding
Copyright Holder. This restriction only applies to the primary font name as
presented to the users.

4) The name(s) of the Copyright Holder(s) or the Author(s) of the Font
Software shall not be used to promote, endorse or advertise any
Modified Version, except to acknowledge the contribution(s) of the
Copyright Holder(s) and the Author(s) or with their explicit written
permission.

5) The Font Software, modified or unmodified, in part or in whole,
must be distributed entirely under this license, and must not be
distributed under any other license. The requirement for fonts to
remain under this license does not apply to any document created
using the Font Software.

TERMINATION
This license becomes null and void if any of the above conditions are
not met.

DISCLAIMER
THE FONT SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO ANY WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT
OF COPYRIGHT, PATENT, TRADEMARK, OR OTHER RIGHT. IN NO EVENT SHALL THE
COPYRIGHT HOLDER BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY,
INCLUDING ANY GENERAL, SPECIAL, INDIRECT, INCIDENTAL, OR CONSEQUENTIAL
DAMAGES, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF THE USE OR INABILITY TO USE THE FONT SOFTWARE OR FROM
OTHER DEALINGS IN THE FONT SOFTWARE.


## Nodalia Emoji 1.0

Nodalia Emoji 1.0 by The Nodalia Project Authors uses the same SIL OFL 1.1 licence as Arco. The [Nodalia Design adapter](https://github.com/getnodalia/nodalia-design/tree/9b0cbafc101ee15a931d1e24282c58ba44459e0b/packages/gtk/crate/fonts/nodalia-emoji) bundles the Foundation colour font. Keep the OFL and Unicode data notices with the distributed fonts.

UNICODE LICENSE V3

COPYRIGHT AND PERMISSION NOTICE

Copyright © 2001-2024 Unicode, Inc.

NOTICE TO USER: Carefully read the following legal agreement. BY
DOWNLOADING, INSTALLING, COPYING OR OTHERWISE USING DATA FILES, AND/OR
SOFTWARE, YOU UNEQUIVOCALLY ACCEPT, AND AGREE TO BE BOUND BY, ALL OF THE
TERMS AND CONDITIONS OF THIS AGREEMENT. IF YOU DO NOT AGREE, DO NOT
DOWNLOAD, INSTALL, COPY, DISTRIBUTE OR USE THE DATA FILES OR SOFTWARE.

Permission is hereby granted, free of charge, to any person obtaining a
copy of data files and any associated documentation (the "Data Files") or
software and any associated documentation (the "Software") to deal in the
Data Files or Software without restriction, including without limitation
the rights to use, copy, modify, merge, publish, distribute, and/or sell
copies of the Data Files or Software, and to permit persons to whom the
Data Files or Software are furnished to do so, provided that either (a)
this copyright and permission notice appear with all copies of the Data
Files or Software, or (b) this copyright and permission notice appear in
associated Documentation.

THE DATA FILES AND SOFTWARE ARE PROVIDED "AS IS", WITHOUT WARRANTY OF ANY
KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT OF
THIRD PARTY RIGHTS.

IN NO EVENT SHALL THE COPYRIGHT HOLDER OR HOLDERS INCLUDED IN THIS NOTICE
BE LIABLE FOR ANY CLAIM, OR ANY SPECIAL INDIRECT OR CONSEQUENTIAL DAMAGES,
OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS,
WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION,
ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THE DATA
FILES OR SOFTWARE.

Except as contained in this notice, the name of a copyright holder shall
not be used in advertising or otherwise to promote the sale, use or other
dealings in these Data Files or Software without prior written
authorization of the copyright holder.

SPDX-License-Identifier: Unicode-3.0
