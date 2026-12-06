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

| test | games | TC | result | Elo | kept |
|---|---|---|---|---|---|
| Texel-tuned weights (fm2) vs fm1 | 46 (SPRT [0, 10]: H1) | 10+0.1 | +37 =8 −1 | +365.5 ± 154.7 | yes (`weights.txt`) |
| net r1 (fm1 data, λ 0.5) vs fm2 | 40 (H0) | 10+0.1 | +1 =0 −39 | not estimable | no |
| net r2 (fm2 data, λ 0.5, 40 epochs) vs fm2 | 58 (H0) | 10+0.1 | +7 =9 −42 | −242.7 ± 101.2 | no |
| net r3b (fm2 data, λ 0.1, 12 epochs) vs fm2 | 198 (H1) | 10+0.1 | +93 =70 −35 | +104.8 ± 42.5 | yes (`net.bin`) |

- Texel: Adam, full batch, 3.03 M positions, loss 0.027955 → 0.021270.
- Net 768 → 2×256 (SCReLU) → 1, trained by the Rust CPU trainer (`chessforge-lab train`).
  With λ 0.5 (half the target is the game result) the net memorised games: held-out loss was
  best at epoch 4 and grew after, while training loss kept falling. λ 0.1 fixed it; the trainer
  now scores every epoch on held-out games and keeps the best.
- Inference 1.9× faster with identical results (exact 16/32-bit sums, one-pass accumulator
  updates, AVX2 chosen at run time).
- Not finished (planned for 0.3.1): r3c (24 epochs, held-out 0.005064 vs r3b 0.005349) was
  being tested against r3b when the run was stopped; no result is claimed.

## Phase 3 — data, tuning loop, gauntlet

- Self-play data: `fm1-5k.bin` 3.03 M positions, `fm2-5k.bin` 8.23 M positions, 5000 nodes per
  move, 11 games at a time (own data, no external licence). About 2.6 h of the 8 h budget used.
- Gauntlet: see "0.3.1 measurements" below.

## Phase 4 — endgame tables and book

- Syzygy through Fathom (MIT, vendored in `src-tauri/vendor/fathom`): WDL probes in
  search right after captures and pawn moves, the tables' move at the root. Tables are
  not bundled: the folder is chosen in Engines (only its path is stored) or given
  with the `SyzygyPath` UCI option. The 3-4-5 piece set (290 files, 940 MB) was
  downloaded from tablebase.lichess.ovh into a user folder for the tests.

Effect in games (0.3.1): none measurable. 400 games at 10+0.1, tables on vs off: +68 =264 -68, 0.0 +/- 18.2 Elo (docs/matches/syzygy-on-vs-off.json). Kept: tables are exact where they apply.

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

## 0.3.1 measurements (all 10+0.1, 5 games at a time, Syzygy on)

- Net r3c (24 epochs, lambda 0.1) vs r3b: 600 games, +148 =346 -106, +24.4 +/- 18.2 Elo, LLR 2.27: inconclusive. r3b kept (rule: change only on proven gain).
- Trainer now scores every epoch on held-out games and writes the best epoch.
- Analysis at full power in standard chess uses ForgeMAX (best move and line; other root moves only have bounds, so no worst move). Capped levels and variants keep the internal engine.
- Gauntlet (ForgeMAX 0.3.1 as A; negative = ForgeMAX weaker):

| Opponent | Games | Score | Elo |
|---|---|---|---|
| Stockfish 19, UCI_Elo 3190 (its maximum) | 200 | +9 =40 -151 | -308.2 +/- 54.4 |
| Ethereal 13.07 | 100 | +0 =28 -72 | -315.3 +/- 65.7 |
| Komodo 14.1 | 100 | +6 =10 -84 | -363.2 +/- 115.7 |
| Berserk 14 | 100 | +0 =3 -97 | -726.9 +/- 302.2 |
| Obsidian 16.0 | 100 | +1 =3 -96 | -636.4 +/- 344.1 |
| Komodo Dragon 2 | 100 | +0 =5 -95 | -636.4 +/- 211.0 |

Honest reading: ForgeMAX beats Stockfish limited to 2700 but is far below the top
engines and below Stockfish at UCI_Elo 3190. The 3190 target is not met. Opponents
with strong NNUE nets trained on billions of positions out-evaluate our 3-8 M
position net; more and better data is the open lever.

## Open decisions

- More self-play data and a lambda 0 trial for the net.
- Never claimed: beating full-strength Stockfish.
