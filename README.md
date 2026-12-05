# ChessForge

Local, offline desktop chess studio (Tauri 2 + Rust + React). Engines play,
analyze, teach and compete on a board that supports custom pieces, custom boards
(including 4-player), engine personalities, analysis overlays, mixable themes and
a data-only mod system.

```
npm install
npm run tauri dev        # run
npm run tauri build      # installers
cd src-tauri && cargo test --release   # Rust tests (perft, engine, styles, mods, DB, tournaments)
npm test                 # UI unit tests
cd src-tauri && cargo build --release --bin chessforge-engine --features engine-bin   # ForgeMAX alone, for other UCI GUIs (bench, perft, SyzygyPath)
scripts\sprt.ps1 -Baseline <name>      # current ForgeMAX vs a saved build: Elo ± error, SPRT verdict (chessforge-match)
src-tauri/target/release/chessforge-lab.exe datagen|texel|train|validate   # self-play data, Texel tuning, NNUE training
```

Layout:

| path | what |
|---|---|
| `src-tauri/src/core/` | data-driven rules: descriptors, move generation, FEN/SAN/PGN, games |
| `src-tauri/src/engines/internal/` | original engine (alpha-beta, TT, quiescence, tapered eval) |
| `src-tauri/src/engines/styles/` | personalities as policies on top of one engine |
| `src-tauri/src/engines/uci.rs` | adapter for external UCI engines (standard chess only) |
| `src-tauri/src/engines/forgemax/` | ForgeMAX, the standard-chess engine: bitboards, search, evaluation, NNUE, training, Syzygy, UCI (`chessforge-engine`) |
| `src-tauri/vendor/fathom/` | Fathom (MIT), the Syzygy endgame table reader |
| `src-tauri/src/bin/` | `chessforge-engine`, `chessforge-match` (engine matches with SPRT), `chessforge-lab` (data, tuning, training) |
| `src-tauri/src/mods.rs` | runtime mod loader |
| `src-tauri/src/data.rs` | SQLite: games, opening book, stats, license key |
| `src-tauri/src/tournament.rs` | round-robin / knockout runner |
| `src-tauri/src/app.rs` | Tauri commands (the UI only sends intents) |
| `ui/` | React UI: shell (`App.tsx`), drag-and-drop board (`Board.tsx`), panels, drawers, tutorial (`Tutorial.tsx`), piece sets (`pieceSets.ts`), themes |
| `ui/styles.css` | design system: tokens + components (see `docs/DESIGN_TOKENS.md`) |
| `mods/` | example mods + `mods/README.md` (how to add pieces/boards/engines/themes) |
| `docs/DISTRIBUTION.md` | build, code signing, GPL engines, honest protection limits |
| `docs/DESIGN_TOKENS.md` | colours, type, spacing, radius, elevation, motion; theme layers |
| `CREDITS.md` | third-party fonts and icons with licenses |

Honest limits: external engines can't play variants; "unpredictable" and
"throw" styles are for fun, not for beating strong engines; named-player styles
are inspired-by heuristics; multi-player search is shallow; "learning" means an
opening book + stats, not neural-net training; the admin key is a local soft gate.
