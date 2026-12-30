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
