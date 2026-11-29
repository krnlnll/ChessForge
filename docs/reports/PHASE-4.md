# Phase 4 report — engines and competition

Status: **done and verified** (Rust tests for pairings, formats, Elo and live hook; UI tests; live click-through).

## What landed

| feature | where |
|---|---|
| Internal Elo + history + leaderboard | `data.rs` (`ratings`, `rating_history`, `elo_update`, `rate`, `leaderboard`; every recorded engine-vs-engine game updates ratings), `app.rs::leaderboard`, `ui/compete.tsx::Leaderboard` (table + sparkline) |
| Swiss and Gauntlet | `tournament.rs` (`Format::Swiss`, `Format::Gauntlet`, `swiss_pairings` with backtracking, byes, `rounds`) |
| Live tournament view | `tournament.rs::play_game_live` + `Runner::on_move`, `app.rs` emits `tournament-live` with a full board view, `ui/compete.tsx::LiveCard`, read-only stage board in `ui/App.tsx` |
| New personalities | `engines/styles/mod.rs`: **Romantic** (material 84 %, king attack 250 %, checks, mobility, avoids draws), **Positional** (placement, pawn structure, safety, keeps pieces when ahead) |
| Style duels + comparison | `ui/compete.tsx::StyleDuel` (one engine × chosen styles → round-robin) and `Comparison` (score, W/D/L, decisive %, average length) for any tournament |

## Definition of done — verified

- **Swiss**: Rust test — 5 players over 4 rounds: no rematches, one bye per player, colours balanced (|whites − blacks| ≤ 2). A full 5-player, 3-round Swiss runs 6 games + 3 byes (points add up to 9). Live: a 3-engine Swiss via the app gave 2 games and byes “R1: S3”, “R2: S2”.
- **Gauntlet**: Rust test — the first entrant plays all 4 others; winner set.
- **Elo**: Rust tests — 1500 vs 1500, win → 1516 / 1484; draws between unequal ratings are zero-sum with equal K; after the Swiss + gauntlet all 5 engines are rated with one history point per game. Live: the leaderboard listed the three duel entrants with their games and trend.
- **Live view**: Rust test — the live hook fires during tournament games. Live: “Watch live” showed the current game (Aggressive vs Positional, round RR 1-2) move by move on the main board with standings beside it, auto-advancing to the next pairing.
- **Style duel**: live — ChessForge Internal × Aggressive / Positional / Romantic round-robin ran to completion and the comparison table rendered (score, W/D/L, decisive %, average plies).

## Honest limits / open decisions

1. **Elo is local**: computed only from your games (start 1500, K 32 → 16). It ranks your engines against each other; it is not comparable with FIDE or online ratings. Human seats are not rated.
2. **Engines are identified by their label** (name, plus ELO/style in session games), so renaming an engine starts a new rating.
3. **Personalities are evaluation presets.** With very short think times and a low ply limit (as in the live test) the styles often draw; their differences show more with longer time controls.
4. Swiss pairing uses score groups ranked by points then seed, with backtracking to avoid rematches (not the full FIDE Dutch system). Ties for first place go to the earlier seed.
5. The live view shows one tournament game at a time (the one being played); you cannot take it over.

No new third-party code or data (CREDITS.md unchanged).
