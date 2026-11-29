# Phase 3 report — learning

Status: **done and verified** (Rust 53 tests, UI 10 tests, build clean, live click-through).

## What landed

| feature | where |
|---|---|
| PGN reader (needed to rebuild stored games; reused in Phase 6) | `src-tauri/src/core/pgn.rs` — tags, comments, variations, NAGs, FEN start, SAN matched against legal moves |
| Puzzles from your games | `learn.rs::scan_games` / `check_attempt`, `data.rs` (`puzzles`, `puzzle_scan` tables), `app.rs` (`puzzles_scan` with progress, `puzzles_list`, `puzzle_load`, `puzzle_attempt`) |
| Opening trainer | `app.rs` (`trainer_start`, `trainer_move`, `trainer_reply`, `trainer_known`) using the personal opening book |
| Teacher mode | `learn.rs::explain` (template notes), `app.rs::explain_ply` |
| Guided endgames | `learn.rs::ENDGAMES`, `endgame_hint` (box for KQK/KRK, key squares + opposition for KPK, stalemate warning), `app.rs` (`endgame_start`, `endgame_hint`) |
| UI | new rail item **Learn** → `ui/learn.tsx` (hub drawer, mode cards, teacher card); board overlays for solution arrow, box and key squares; all strings in en/es |

## Definition of done — verified

- **Puzzles**: Rust test records a game where the Human seat blundered (3…Nf6??), scans it, finds the puzzle, accepts the engine move and rejects the blunder, and does not rescan. Live: “Find puzzles in my games” scanned 9 stored games → 2 puzzles; a wrong move showed “Not the best”, “Show solution” drew the arrow, Retry, then g6 → “Correct! (engine's choice: g6)” and the move was played.
- **Opening trainer**: live — Drill as White, 1.e4 → “In your book”, the opponent answered 1…c5 from the book; the counter shows in-book moves and deviations; leaving the book lists the known moves with games and score.
- **Teacher**: Rust test (Qxf7+ → capture, check, loose queen). Live: after 1.e4 d5 the card said “A sound move · It creates a threat against the pawn on e4”.
- **Endgames**: Rust test (KQK box shrinks with a queen move; KPK key squares d4/e4/f4 for Ke3+Pe2). Live: Queen vs king → Hint → “Shrink the box: Qd3 cuts the king's area from 36 to 16 squares”, box drawn on the board; the engine defends.

## Honest limits / open decisions

1. **Puzzles come from standard-chess games** where a seat was labelled Human (engine-vs-engine games are skipped). Variant games are not turned into puzzles.
2. A puzzle answer is right if it is the stored best move **or** the engine rates it within ~4 % win probability of it (so alternative mates count).
3. **The trainer's “repertoire” is your whole personal book** (moves recorded from all stored games, any seat). There is no separate, hand-edited repertoire yet.
4. **Teacher notes are templates** from simple signals (capture, check, new threat, loose pieces, doubled/isolated pawns, king shelter, verdict vs engine best). They can be noisy; the card says it is not a human coach.
5. Endgame hints: box size and key-square rules are classic simplifications (rook-pawn exceptions are not modelled).
6. Puzzles, trainer and endgame games are not recorded into the learning database.

No new third-party code or data (CREDITS.md unchanged).
