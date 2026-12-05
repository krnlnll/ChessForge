# ForgeMAX — version 0.3.0 report

Machine for every number below: Ryzen 5 5600GT (6 cores, 12 threads), 13.9 GB RAM,
Windows 11. Matches use `chessforge-match` (own runner, game clocks, flag-fall margin
50 ms), the named book's sound lines (8 plies, each opening played with both
colours), 5 games at a time, one thread and 64 MB hash per engine unless stated.
Elo is from the pentanomial counts (pairs of games); the error is ±1.96 standard
errors. Stockfish anchors use `UCI_LimitStrength`/`UCI_Elo`, whose scale is
calibrated by its authors at longer time controls; at 10+0.1 the numbers are a
comparison point, not a rating list.

Raw results: `docs/matches/*.json`.

## Phase 0 — harness

- `chessforge-match` (`src-tauri/src/bin/chessforge-match.rs`): clocks or fixed time
  or nodes per move, pentanomial SPRT (`sprt_penta`), early stop, `--fixed` for a
  set number of games, per-engine UCI options (`--a-option`, `--b-option`), how each
  game ended (time losses show up), JSON output, result stored in the app's Lab
  history.
- `scripts/sprt.ps1`: builds, then current build vs a saved one
  (`.baselines/<name>.exe`, not in git) → Elo ± error and the SPRT verdict.
- Concurrency: default cores − 1, at most 5 for strength tests; up to 100 allowed
  with a warning (CLI and Lab), meant for self-play data.

## Phase 1 — search and bitboards

ForgeMAX is a new engine for standard chess (`src-tauri/src/engines/forgemax/`):
bitboards with magic sliders, copy-make, pseudo-legal generation with a legality
check, Stockfish-style SEE, a 4-way bucketed lockless table, PVS with aspiration,
RFP, razoring, null move with verification, ProbCut, IIR, LMP, futility, history and
SEE pruning, singular/double/negative extensions, LMR, butterfly/capture/continuation
/countermove histories, pawn correction history, lazy SMP, soft/hard time limits.

| test | games | TC | result | Elo |
|---|---|---|---|---|
| ForgeMAX (fm1) vs Wave 10 engine | 40 (SPRT [0, 5] stopped: H1) | 10+0.1 | +40 =0 −0 | not estimable (no losses); far above +5 |
| Wave 10 engine vs Stockfish UCI_Elo 2200 | 100 | 10+0.1 | +58 =4 −38 | +70.4 ± 67.5 |
| ForgeMAX (fm1) vs Stockfish UCI_Elo 2700 | 100 | 10+0.1 | +54 =11 −35, no time losses | +66.8 ± 61.4 |

Speed: bench (12 positions) 1.55 M nodes/s for ForgeMAX vs 0.42 M for the Wave 10
engine on one thread.

## Phase 2 — evaluation: Texel tuning and NNUE

(in progress)

## Phase 3 — data, tuning loop, gauntlet

(in progress)

## Phase 4 — endgame tables and book

- Syzygy through Fathom (MIT, vendored in `src-tauri/vendor/fathom`): WDL probes in
  search right after captures and pawn moves, the tables' move at the root. Tables are
  not bundled: the folder is chosen in Engines (only its path is stored) or given
  with the `SyzygyPath` UCI option. The 3-4-5 piece set (290 files, 940 MB) was
  downloaded from tablebase.lichess.ovh into a user folder for the tests.

(measurement in progress)

## Visualizer

- The camera is never touched by data updates; orbit, pan and zoom persist (also
  across tab switches). Checked live over CDP: a real drag, then a new ForgeMAX
  search that changed the graph from 10 to 14 layers; the saved camera moved only by
  the damping's last 0.006 units.
- Fixed: the view stopped drawing after a remount (a cleared timer handle was not
  reset).
- With a ForgeMAX net, the evaluation layer shows the net's strongest hidden neurons
  and the real input weights from the pieces (`mind_net`), only for ForgeMAX
  searches.

## Open decisions

(filled at release)
