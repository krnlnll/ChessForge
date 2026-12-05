# Credits

Everything not listed here (UI, logo mark, the six built-in piece sets, the
Kawaii / Samurai / Steampunk piece-set mods, the example mod art, the synthesised
move sounds) is original work made for ChessForge.

| asset | source | license | how it is used |
|---|---|---|---|
| Inter (variable) | Google Fonts, via npm `@fontsource-variable/inter` | SIL Open Font License 1.1 | UI font, bundled offline |
| Space Grotesk (variable) | Google Fonts, via npm `@fontsource-variable/space-grotesk` | SIL Open Font License 1.1 | display/heading font, bundled offline |
| Lucide icons | npm `lucide-react` (https://lucide.dev) | ISC | rail, top bar and button icons |
| `zip` crate | crates.io `zip` 9.x | MIT | mod export / import as .zip |
| `flate2`, `miniz_oxide`, `zlib-rs` (deflate for `zip`) | crates.io | MIT OR Apache-2.0 / MIT OR Zlib OR Apache-2.0 / Zlib | compression inside .zip files |
| ECO opening names | lichess-org/chess-openings (`a.tsv`–`e.tsv`, 3 865 lines, ~395 KB) — https://github.com/lichess-org/chess-openings | CC0-1.0 (public domain; text in `src-tauri/src/core/eco-COPYING.txt`) | bundled as `src-tauri/src/core/eco.tsv`, matched locally by position |
| Default opening book (20 lines) | Same data set: 20 rows copied verbatim from `eco.tsv` (a test checks each row) | CC0-1.0 | bundled as `src-tauri/src/book.tsv`; editable per profile in the app |
| Named opening book (500 lines) | Same data set: 500 rows copied verbatim from `eco.tsv`; the "by" column (creator / player credits such as Witty Alien for the Alien Gambit, Eric Rosen for the Stafford Gambit) is a ChessForge annotation, not part of the data set | CC0-1.0 (rows); annotations are ChessForge's own | bundled as `src-tauri/src/named_book.tsv`; copy it in the Engine Lab to edit |
| `gifenc` | npm `gifenc` 1.0.3 | MIT | animated GIF export |
| Fathom (Syzygy table reader) | https://github.com/jdart1/Fathom, © Ronald de Man, basil00, Jon Dart; vendored in `src-tauri/vendor/fathom` with its `LICENSE` | MIT | ForgeMAX reads Syzygy endgame tables from a folder the user chooses |
| `cc` crate | crates.io `cc` 1.x | MIT OR Apache-2.0 | builds Fathom at compile time |
| Tauri updater + process plugins | crates.io `tauri-plugin-updater`, `tauri-plugin-process` 2.x; npm `@tauri-apps/plugin-updater`, `@tauri-apps/plugin-process` | MIT OR Apache-2.0 | opt-in signed updates from krnlnll/ChessReleases Releases, restart after install |

Fonts are packaged into the app, so it never contacts Google Fonts at runtime.
The OFL allows bundling and redistribution, including in commercial software, as
long as the fonts are not sold on their own.

No chess.com, lichess or other third-party piece sets, logos or sprites are used.

## three.js (optional 3D board)

- Package `three` 0.181.2 (npm), **MIT** license, © three.js authors. Used only by the optional 3D board (`ui/Board3D.tsx`), loaded on demand. The piece shapes are simple original geometry made in code.

## Syzygy endgame tables (not bundled)

The tables are never shipped with ChessForge. The user downloads them (for
example the 3-4-5 piece set, about 1 GB, from https://tablebase.lichess.ovh/tables/standard/)
and chooses the folder in Engines; only the path is stored.
