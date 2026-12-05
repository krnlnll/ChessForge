# Wave 9 report: Engine Lab part two, a book of named lines, epic mode

Rust tests: 165 pass, 6 ignored (benchmarks and engine matches). UI tests: 21 pass.
Each part below was checked in the real app over WebView2 remote debugging with a clean console.

## 1. Job queue

- Long measurements (SPRT matches, leagues, SPSA, EPD batteries, disagreements, falls) run one at a
  time on a background thread that blocks on a channel (no polling while idle). At most 12 jobs
  active; the list keeps the newest 40.
- Each job reports progress and a partial result, can be stopped, and lands in the Lab history when
  it ends (stopped jobs keep what they measured). The app shows a toast when a job ends, even with
  the Lab closed ("lab-job" event). The Lab inspector lists running jobs with their progress.

## 2. Matches and leagues

- **SPRT** between two configurations: pairs of games from the same opening with colours swapped,
  GSPRT with a normal approximation, bounds ±ln(19) (α = β = 5 %), Elo with its error, a
  log-likelihood bar and curve. Games are adjudicated (±10 pawns for 4 moves; a quiet draw after
  move 40). Each side may play from its own book plan.
- **Anchor**: play against a UCI engine the user installed (optionally limited with
  UCI_LimitStrength); nothing is bundled.
- **League** of 3 to 8 configurations, round robin, ratings from a logistic fit (average 0).
- Fixed in this wave: the SPRT could stop after 2 or 3 decisive games (almost no variance, so the
  ratio exploded) and a second worker could overwrite the verdict. Now nothing is decided before
  32 games and a verdict, once reached, stays (tested).

## 3. Tuning

- The eight search margins (reverse futility, futility, aspiration window, late move pruning base,
  LMR step, null move base, ProbCut, singular) are editable, clamped, and saved with the switches.
- **Sweep**: one margin at up to 8 values on the benchmark (time, nodes, same moves).
- **SPSA**: up to 6 margins nudged up and down with games, moving toward the side that scored more.
- **Thread scaling**: the benchmark with 1, 2, 4… threads (speed-up and efficiency).

## 4. Probes

- **Search tree**: the last iteration of one search, node by node (up to 20 000 nodes), each with
  why it ended (cut, table cut, reverse futility, null move, ProbCut, late move / futility / hanging
  pruning, quiescence, draw, mate), its window, reductions, extensions, re-searches and singular
  checks. Filter by cause; a detail panel explains the selected node.
- **Move ordering**: which kind of move caused each cut-off (table move, capture, killer,
  countermove, other quiet), where it stood in the order, and a heat map of target squares.
  Example run (depth 5): 83.9 % of 26 516 cut-offs from the first move tried.
- **Time profile**: move generation, evaluation, table and quiescence (timers; work inside
  quiescence counts in both rows).
- **Transposition table**: fill, entries by depth, exact/lower/upper, replacement rate, and a
  recommended size for a given time per move.
- **Evaluation breakdown**: material, placement, mobility, king safety, pawns and the rest, for two
  positions side by side.
- **Thought on the board**: the thought flow now draws, depth by depth, the expected line as
  numbered arrows, with a play button.

## 5. Test batteries

- **EPD**: paste or open a file (4 MB at most), check it, save it as a suite, run it at 1 to 4
  think times in parallel. Only files the user loads; none are bundled.
- **Disagreements**: positions from the user's games where two configurations choose different
  moves; a deeper default search acts as referee; the result can be saved as an EPD suite.
- **Falls**: moves in the user's games after which the evaluation dropped, each searched again for
  a better move.

## 6. Books and saved configurations

- **Named book**: 500 lines copied verbatim from the bundled CC0 lichess data set, with credits:
  content creators (Witty Alien's Alien Gambit, Eric Rosen's Stafford Gambit and Fishing Pole,
  Hikaru Nakamura's Bongcloud), players known for a line (Kramnik's Berlin, Carlsen's Sveshnikov,
  Fischer and Kasparov's Najdorf…) and names. The Alien Gambit line
  (1. e4 c6 2. d4 d5 3. Nc3 dxe4 4. Nxe4 Nf6 5. Ng5 h6 6. Nxf7) was checked against Chess.com's
  creator-of-the-month article on Witty Alien.
- Own books (up to 40, 5 000 lines each): create, copy, rename, delete, add a line with a credit,
  import PGN. Filters: creators, players, gambits, no credit.
- The book plan (book, which lines, how many plies) combines with configurations: per side in a
  match, inside a saved configuration, and for normal games.
- **Saved configurations** (switches, margins, optional book plan) can be applied, used in matches
  and leagues, and exported as a mod (`user_mods/lab-<name>/`); mods can ship them too.

## 7. History and reports

- Every result is kept in SQLite (`lab_runs`, newest 500), can be reopened and deleted, and
  exported as a Markdown or HTML report (table cells and HTML escaped; tested).

## 8. New search techniques

Countermove, continuation history (with gravity), correction history (pawn structure), singular
extensions, ProbCut and hanging-move pruning, each a switch with a note in the Lab graph.

Strength check, 400 games per row at 60 ms per move, named-book openings, default against the same
search with that switch off:

| Row | W / D / L | Elo |
|---|---|---|
| All six off | 189 / 48 / 163 | +23 ± 32 |
| Countermove off | 178 / 44 / 178 | +0 ± 32 |
| Continuation history off | 176 / 59 / 165 | +10 ± 32 |
| Correction history off | 188 / 36 / 176 | +10 ± 33 |
| Singular extension off | 187 / 36 / 177 | +9 ± 33 |
| ProbCut off | 180 / 54 / 166 | +12 ± 32 |
| Hanging-move pruning off | 179 / 44 / 177 | +2 ± 32 |

No row is below zero and the six together gain about 23 Elo, but 400 games are not enough to
confirm it (no SPRT verdict). All six stay on by default; the Lab's SPRT can settle each one.

## 9. Epic mode (and no more sparks)

- The capture sparks are gone from normal play.
- **Epic mode** (Settings → Look and feel, or the command palette; off by default): a capture shows
  flames, embers and a shock ring and shakes the board; a check brings cinema bars, a push toward
  the king, a ring and a "Check" banner; checkmate is longer and bigger, with fire on the king, and
  the end-of-game summary waits for it. Off under reduced motion and E-ink.
