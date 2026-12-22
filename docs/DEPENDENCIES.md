# Dependencies

Every direct dependency, its licence, and whether it builds for the web (`wasm32-unknown-unknown`).
Add a row before adding a dependency. Allowed by default: MIT, Apache-2.0, BSD, zlib, MPL. Bundled fonts may also be SIL OFL (DECISIONS #12).

| Crate | Version | Used by | Licence | WASM | Why |
|---|---|---|---|---|---|
| winit | 0.30 | prism-app | Apache-2.0 | Yes | Window and input events |
| wgpu | 30 | prism-app, prism-render | MIT OR Apache-2.0 | Yes (WebGPU, WebGL2 fallback) | GPU access |
| egui | 0.37 | prism-app, prism-ui | MIT OR Apache-2.0 | Yes | Panels and controls (no built-in fonts) |
| egui-wgpu | 0.37 | prism-app | MIT OR Apache-2.0 | Yes | Draws egui with wgpu |
| egui-winit | 0.37 | prism-app | MIT OR Apache-2.0 | Yes | Feeds winit events to egui |
| log | 0.4 | prism-app | MIT OR Apache-2.0 | Yes | Logging facade |
| web-time | 1.1 | prism-app | MIT OR Apache-2.0 | Yes | `Instant` that works in the browser |
| serde | 1.0 | prism-app, core crates | MIT OR Apache-2.0 | Yes | Keymap and model file formats |
| serde_json | 1.0 | prism-app, prism-topo, prism-doc, prism-file | MIT OR Apache-2.0 | Yes | Keymap, model and `.prism` manifest as JSON. The `float_roundtrip` feature is on, so f64 values come back bit for bit |
| glam | 0.34 | prism-math, prism-render (and the crates above them) | MIT OR Apache-2.0 | Yes | f64 vectors and rotations |
| robust | 1.2 | prism-math | MIT OR Apache-2.0 | Yes | Exact orientation predicates (Shewchuk) |
| proptest | 1.12 | prism-ops, prism-doc (tests only, native only) | MIT OR Apache-2.0 | No (not needed: tests run natively) | Property tests |
| bytemuck | 1.25 | prism-render | Zlib OR Apache-2.0 OR MIT | Yes | Vertex and uniform data as bytes for the GPU (already used inside wgpu and egui) |
| pollster | 1.0 | prism-render (tests only) | Apache-2.0 OR MIT | n/a | Waits for the GPU in the screenshot tests |
| env_logger | 0.11 | prism-app (native only) | MIT OR Apache-2.0 | n/a | Log output on the console |
| pollster | 1.0 | prism-app (native only) | Apache-2.0 OR MIT | n/a | Waits for GPU setup natively |
| console_log | 1.0 | prism-app (web only) | MIT OR Apache-2.0 | Yes | Log output in the browser console |
| console_error_panic_hook | 0.1 | prism-app (web only) | Apache-2.0/MIT | Yes | Panics show in the browser console |
| wasm-bindgen-futures | 0.4 | prism-app (web only) | MIT OR Apache-2.0 | Yes | Async GPU setup in the browser |
| web-sys | 0.3 | prism-app (web only) | MIT OR Apache-2.0 | Yes | Reduce-motion setting, local storage for the keymap, keymap download and file picker, Mac detection |
| js-sys | 0.3 | prism-app (web only) | MIT OR Apache-2.0 | Yes | Builds the keymap download |
| wasm-bindgen | 0.2 | prism-app (web only) | MIT OR Apache-2.0 | Yes | Callbacks for the keymap file picker |
| windows-sys | 0.59 | prism-app (Windows only) | MIT OR Apache-2.0 | n/a | Reads Windows' animation setting (reduce motion) |
| objc2-app-kit | 0.3 | prism-app (macOS only) | Zlib OR Apache-2.0 OR MIT | n/a | Reads macOS's reduce-motion setting |

## Fonts (bundled in `crates/prism-ui/assets/fonts/`)

| Font | Files | Licence | Note |
|---|---|---|---|
| IBM Plex Sans | Regular, Medium, SemiBold (TTF) | SIL OFL 1.1, Reserved Font Name "Plex" | IBM's original files, unmodified (subsetting or converting would count as a modified font, which may not use the name). Licence text in `assets/fonts/OFL.txt`. |
| IBM Plex Mono | Regular, Medium (TTF) | SIL OFL 1.1, Reserved Font Name "Plex" | As above. |
| IBM Plex Serif | Regular (TTF) | SIL OFL 1.1, Reserved Font Name "Plex" | As above (IBM's own file, unmodified; added for the Text tool, Annotation & Sections part 3). `prism-text` uses Plex Sans, Serif and Mono Regular: the three fonts text can be set in, no system fonts (owner, 2026-11-18). |

## Text (Annotation & Sections part 3)

| Crate | Version | Used by | Licence | Web | Note |
|---|---|---|---|---|---|
| rustybuzz | 0.20 | prism-text | MIT | Yes (pure Rust, checked: the web build compiles) | Shaping (kerning, ligatures, marks) for text in the three bundled fonts. A port of HarfBuzz. Brings core_maths (MIT), unicode-bidi-mirroring, unicode-ccc (MIT OR Apache-2.0) and unicode-script (MIT OR Apache-2.0); bitflags, bytemuck, smallvec, ttf-parser and unicode-properties were already in the tree |
| ttf-parser | 0.25 | prism-text | MIT OR Apache-2.0 | Yes | Glyph outlines (already in the tree through egui's font code) |

## Indirect dependencies outside the default list

Checked with `cargo metadata` for Windows, macOS and the web. All are permissive.

| Crate | Licence | Note |
|---|---|---|
| libloading | ISC | Permissive, equivalent to MIT |
| self_cell | Apache-2.0 OR GPL-2.0-only | We use it under Apache-2.0 |
| unicode-ident, unicode-properties | (MIT OR Apache-2.0) AND Unicode-3.0 | Unicode data licence, permissive |
| arrayref | BSD-2-Clause | Permissive |
| rustix, linux-raw-sys, wasip2, wit-bindgen | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | Test tools only (through proptest); we use them under MIT or Apache-2.0 |
| walkdir, same-file | Unlicense/MIT | We use them under MIT |

## Tools (not linked into Prism)

| Tool | Licence | Use |
|---|---|---|
| trunk 0.22.1 | MIT OR Apache-2.0 | Builds and bundles the web version |
| Node.js | MIT | Runs `scripts/import_prototype.js`, which copies the prototype's action tables into Rust (only when they change) |
| zip | 9.4 | prism-file | MIT | Yes (default features off: deflate only, no C) | The `.prism` container (PLAN 1.13) |
| flate2 | 1.1 | prism-file, prism-app (MCP screenshots as PNG) | MIT OR Apache-2.0 | Yes (`rust_backend`: miniz_oxide, pure Rust) | Deflate for the zip |
| postcard | 1.1 | prism-file | MIT OR Apache-2.0 | Yes | The geometry entry: compact, f64 stored as raw bits |
| rfd | 0.17 | prism-app (native only) | MIT | Not used on the web (the browser's pickers are) | Open and save dialogs. On Linux the `xdg-portal` backend, pure Rust |
| quick-xml | 0.42 | prism-file | MIT | Yes | Reading 3MF's XML (we write 3MF ourselves, DECISIONS #25) |
| interprocess | 2.4 | prism-app (Windows and Linux) | 0BSD OR Apache-2.0 (used under Apache-2.0) | Not used on the web | A later start hands its files to the running Prism (brief 11) |
| objc2, objc2-foundation | 0.6, 0.3 | prism-app (macOS only) | MIT | Not used on the web | The Apple event for double-clicked files (winit does not pass it on) |
| ureq | 3.5 | prism-app (native only) | MIT OR Apache-2.0 | Not used on the web | Downloads updates (brief 20). Default features off; `native-tls-no-default`, so the system's TLS and certificates are used |
| native-tls | 0.2 | prism-app (native only, through ureq) | MIT OR Apache-2.0 | Not used on the web | Schannel on Windows, Security framework on macOS, OpenSSL on Linux (CI only) |
| sha2 | 0.10 | prism-app, prism-doc | MIT OR Apache-2.0 | Yes | Checks a downloaded update against its published SHA-256; names texture images by their content (Basic Materials part 2) |
| image | 0.25 | prism-doc, prism-file, prism-tools, prism-app | MIT OR Apache-2.0 | Yes (default features off: `png`, `jpeg`, `hdr` and `exr` only, pure Rust) | Reads texture images (Basic Materials part 2) and sky images (Rendering part 3). For EXR it brings exr and lebe (BSD-3-Clause), bit_field, multiversion, multiversion-macros and target-features (MIT OR Apache-2.0) and zune-inflate (MIT OR Apache-2.0 OR Zlib). Brings png (MIT OR Apache-2.0), zune-jpeg and zune-core (MIT OR Apache-2.0 OR Zlib), moxcms and pxfm (BSD-3-Clause OR Apache-2.0), byteorder-lite (Unlicense OR MIT) |
| tiny_http | 0.12 | prism-app (native only) | MIT OR Apache-2.0 | Not used on the web (browsers cannot listen) | The local MCP server's HTTP (brief 21) |
| arris-geom, arris-math, arris-topo, arris-ops, arris-check | =0.10.0 (pinned) | prism-kernel only | MIT OR Apache-2.0 | Yes, no threads (NURBS Spike) | The NURBS kernel behind the `Kernel` trait (DECISIONS #9): skinning (Loft) and revolution; since Fillet Joins step A also solids (arris-topo: topology and the builder; arris-ops: building a checked solid, volumes, later fillets and booleans; arris-check: its checker, pulled in by arris-ops). The solid crates bring no new third-party crates. Pre-1.0, so pinned and used in one crate. Brings nalgebra and simba (Apache-2.0), approx (Apache-2.0), libm (MIT), num-traits, num-complex, num-integer, num-rational, typenum, matrixmultiply, rawpointer and thiserror (MIT OR Apache-2.0), wide and safe_arch (Zlib OR Apache-2.0 OR MIT) |
| arris-io, arris-mesh (and arris-check used directly) | =0.10.0 (pinned) | prism-kernel only | MIT OR Apache-2.0 | Yes (checked: the web build compiles) | STEP AP214 in and out (Solids & CAD part 5, brief 44): the kernel's own Part 21 reader and writer, assemblies, colours and units. Default features off (no serde). arris-mesh comes with it; no new third-party crates beyond thiserror, already in the tree |
| arboard | 3.4 (default features off) | prism-app (macOS and Linux only) | MIT OR Apache-2.0 | Not used on the web | The system clipboard, text only: a copied clip goes there so another Prism window can paste it (closing gaps, group 3). Its other dependencies (objc2 crates on macOS; x11rb and libloading, ISC, on Linux) were already in the build. Not on Windows: its Windows backend, clipboard-win and error-code, is BSL-1.0, which is not on our list; they appear in Cargo.lock but are never built. `clipboard.rs` calls Win32 there instead (windows-sys features `Win32_System_DataExchange`, `Win32_System_Memory`) |
| winresource | 0.1 | prism-app (build script, Windows only) | MIT | Not used on the web or other systems (a Windows-only build dependency) | Puts `packaging/windows/Prism.ico` in the Windows .exe so File Explorer, shortcuts and the taskbar show the program's icon. Uses the Windows SDK's resource compiler; if it is missing the build still works without the icon. Brings toml, serde_spanned and toml_writer (MIT OR Apache-2.0; toml_datetime, toml_edit and winnow were already in the tree) and version_check (MIT OR Apache-2.0) |
| muda | 0.19 (default features off) | prism-app (macOS only) | Apache-2.0 OR MIT | Not used on the web | The Mac's system menu bar (brief 68 part 5). New with it: crossbeam-channel and keyboard-types (MIT OR Apache-2.0); the rest (dpi, png, thiserror, once_cell, the objc2 crates) was already in the tree |
