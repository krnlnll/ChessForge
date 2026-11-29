# Phase 6 report — data and games

Status: **done and verified** (Rust 62 tests, UI 10 tests, live click-through).

## What landed

| feature | where |
|---|---|
| ECO names (local) | `src-tauri/src/core/eco.rs` + bundled `eco.tsv` (lichess chess-openings, CC0) — each line replayed once into a position key (hash without the en-passant square), so transpositions get the same name |
| PGN import | `core/pgn.rs` (from Phase 3), `app.rs` `pgn_read` (list + per-game check), `pgn_open` (open on the board), `pgn_import_db` (store for search; not learned) |
| Searchable database | `data.rs` `eco`/`opening` columns (migration + backfill), `search_games` (text in players/opening/ECO/moves, result, board, date range), `app.rs` `games_search`, `stored_open`; UI `ui/data.tsx::GamesBrowser` in the Database drawer |
| Opening explorer | `app.rs::opening_info` (current name + each legal move's resulting opening + your book results); UI `OpeningCard` in the side panel, click a move to play it |
| Export PNG / GIF | `app.rs` `game_frames`, `save_bytes` (only .png/.gif, ≤ 50 MB); `ui/exporter.ts` draws frames with the chosen piece art and encodes the GIF with `gifenc`; buttons in the Moves card |

## Definition of done — verified

- **PGN import**: Rust tests (tags, comments, variations, FEN start, round trip, illegal move reported with its number). Live: a 2-game PGN file listed as “Ana Torres – Luis Pérez 1-0, 22 plies” and “Luis Pérez – Ana Torres 0-1, 18 plies”, opened on the board, and imported into the database (2 imported, 0 failed).
- **Searchable DB**: Rust test (text matches opening name / ECO / players, board filter, imported games are not learned — no book, stats or ratings — and old rows get their opening backfilled). Live: searching “Najdorf” in the Database form found “B90 Sicilian Defense: Najdorf Variation, English Attack”; searching “Ruy” and pressing Open loaded that 22-ply game.
- **ECO names**: Rust test (1.e4 e5 2.Nf3 Nc6 3.Bb5 → C60 Ruy Lopez; Sicilian; a later non-book move keeps the last name; 1.Nf3 d5 2.d4 and 1.d4 d5 2.Nf3 give the same name). Live: the Opening card lists the next moves with their names (c4 → A10 English Opening …) and your results.
- **GIF / PNG**: live — the app's exporter produced a 720 px PNG (52 KB) of the final position and a 23-frame 360 px GIF (303 KB); both files open correctly.

## Licenses / data added (CREDITS.md)

- **ECO data**: lichess-org/chess-openings (`a.tsv`–`e.tsv`, 3 865 lines, ~395 KB), **CC0-1.0** (confirmed through the repository's license API and README; the CC0 text is bundled as `eco-COPYING.txt`). Downloaded once at build time into an isolated folder and embedded; the app never goes online for it.
- **gifenc** 1.0.3 (npm), **MIT**.

## Honest limits / open decisions

1. ECO names cover **standard chess only**; variants show no opening name.
2. The **Export buttons use the native save dialog**; the live test called the same exporter and `save_bytes` with a path (the dialog was not clicked through). The PNG/GIF use the board colours and piece set active at export time.
3. Imported games keep the PGN's own result and players; they never feed your opening book, statistics, puzzles or engine ratings.
4. PGN files are limited to 10 MB / 5 000 games per read; search returns up to 200 rows (newest first).
5. Dates in the database are when a game was stored (or imported), not the PGN's `Date` tag.
