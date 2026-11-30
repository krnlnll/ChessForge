# ChessForge

Local, offline desktop chess studio (Tauri 2 + Rust + React). Engines play,
analyze, teach and compete on a board that supports custom pieces, custom boards
(including 4-player), engine personalities, analysis overlays, mixable themes and
a data-only mod system.

```
npm install
npm run tauri dev        # run
npm run tauri build      # installers
cd src-tauri && cargo test --release   # Rust tests (mods, DB, tournaments, app)
cd src-tauri && cargo test --release -p chessforge-core   # perft, engine, styles, review, book
npm test                 # UI unit tests
```

Layout:

| path | what |
|---|---|
| `core/` | **shared crate** `chessforge-core` (also used by ChessForge Lite for Android, krnlnll/ChessForgeAPP) |
| `core/src/core/` | data-driven rules: descriptors, move generation, FEN/SAN/PGN, games |
| `core/src/engines/internal/` | original engine (alpha-beta, TT, quiescence, tapered eval) |
| `core/src/engines/styles/` | personalities as policies on top of one engine |
| `core/src/engines/uci.rs` | adapter for external UCI engines (standard chess only) |
| `src-tauri/src/mods.rs` | runtime mod loader |
| `src-tauri/src/data.rs` | SQLite: games, opening book, stats, license key |
| `src-tauri/src/tournament.rs` | round-robin / knockout runner |
| `src-tauri/src/app.rs` | Tauri commands (the UI only sends intents) |
| `ui/` | React UI: shell (`App.tsx`), drag-and-drop board (`Board.tsx`), panels, drawers, tutorial (`Tutorial.tsx`), piece sets (`pieceSets.ts`), themes |
| `ui/styles.css` | design system: tokens + components (see `docs/DESIGN_TOKENS.md`) |
| `mods/` | example mods + `mods/README.md` (how to add pieces/boards/engines/themes) |
| `docs/DISTRIBUTION.md` | build, code signing, signed updates and releases (krnlnll/ChessReleases), GPL engines |
| `.github/workflows/release.yml` | publishes the desktop installer + Android APK to krnlnll/ChessReleases |
| `docs/DESIGN_TOKENS.md` | colours, type, spacing, radius, elevation, motion; theme layers |
| `CREDITS.md` | third-party fonts and icons with licenses |

Honest limits: external engines can't play variants; "unpredictable" and
"throw" styles are for fun, not for beating strong engines; named-player styles
are inspired-by heuristics; multi-player search is shallow; "learning" means an
opening book + stats, not neural-net training; the admin key is a local soft gate.
