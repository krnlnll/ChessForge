# Wave 10 report: the Max style, a stronger engine, a book with evaluations, a UCI engine

Rust tests: 175 pass, 8 ignored (benchmarks, engine matches, book generator). UI tests: 21 pass.
Checked in the real app over WebView2 remote debugging: a game against Forge Max (book reply from a
sound line), the Lab duel with nodes per move and the pentanomial line, the 951-line book, 27/28
switches on. Fixed on the way: a search with an unbounded time (fixed depth or nodes) overflowed in
the smart-time step (`move_time_ms * 7`) and stopped Lab jobs with an internal error; now
saturating, with a regression test.

## 1. The Max style ("Forge Max")

A style that uses everything the app has to win:

- every search technique that measured as a gain, all cores but one, a 256 MB table;
- the endgame tables when the position is in them;
- only **sound** book lines (the engine sees them within ±0.50 pawns), up to 16 plies;
- no strength limit, depth 64, unlimited nodes;
- 1.5x the thinking time when the position is critical (the score swung by 0.60 or more since its
  last move, or it is in check), with the note "Critical position: thinking longer.";
- dynamic contempt: when it is ahead (more than +1.00) it avoids draws harder (+30); when it is
  clearly behind (below −1.50) it is happy with a draw (−40); otherwise +10.

It is in the style list and the engine ladder (`mods/engine-ladder/engines/max.json`). Against an
external UCI engine the style removes the strength limit too.

## 2. Search: ten new switches

Each is a switch in the Engine Lab with a note in its graph and a risk line on hover (all 28
switches now have one):

| Switch | What it does |
|---|---|
| Static exchange (SEE) | swap-off count on one square (x-rays included); losing captures go last, are skipped in quiescence, and losing moves near the leaves are pruned |
| Capture history | per piece, target square and captured piece; orders captures of equal value |
| Razoring | at 3 plies or less, far below alpha, a quiescence search decides |
| Mate distance pruning | narrows the window once a shorter mate is known |
| Recapture extension | on the main line, a recapture on the same square is searched one ply deeper |
| Pawn on the 7th extension | a pawn reaching the rank before promotion is searched one ply deeper |
| Logarithmic reductions | LMR from a log(depth) x log(move) table (its divisor is a new margin) |
| Null move verification | in endgames and at depth 12+, a null-move cutoff is checked without null moves (zugzwang) |
| Checks in quiescence (off by default, see 4) | first quiescence ply tries quiet checks; a side in check there tries every evasion and can be mated; quiescence results are kept in the table |
| Evaluation cache | 65 536 evaluations and 4 096 pawn structures remembered |

Also: a 4-slot bucket transposition table with an age (generation) and replacement by
depth − 8 · age, prefetch of the next entry, and an aspiration window that widens only on the
side that failed. Two new margins: razoring (250 per ply) and the reduction divisor (2.25).

## 3. Evaluation

- Bishop pair, rooks on open and half-open files.
- Passed pawns against the kings (the king's distance to the promotion square), threats
  (pieces attacked by pawns or by cheaper pieces, hanging pieces), and a tempo bonus.
- King danger grows with the number of attackers (weights 0, 0.5, 1, 1.4, 1.7, 1.9, 2, 2).
- Endgame scaling: no pawns and less than a rook up is a likely draw (two knights: a draw);
  opposite-coloured bishops halve the score; a lone king is driven to the edge (to the right
  corner for bishop and knight).
- Two new weights in the evaluation editor: threats (100 %) and tempo (12).
- Tested: the evaluation is the same for a position and its colour mirror; scaling and mop-up
  behave as described; one thread searching twice gives the same nodes and move.

## 4. Measurements

Benchmark (5 positions, depth 8, one thread):

| Search | Nodes | ms |
|---|---:|---:|
| Default | 345 428 | 1 139 |
| Without the Wave 10 switches | 391 465 | 1 259 |
| Classic | 23.8 M | 44 358 |

SPRT matches at 60 ms per move from named-book openings (H0 −10, H1 +10, α = β = 5 %):

| Default against | W / D / L | Elo | Verdict |
|---|---|---|---|
| Wave 9 (search and evaluation) | 59 / 4 / 15 | +222 ± 94 | H1 |
| Wave 9 search, new evaluation | 98 / 18 / 52 | +98 ± 52 | H1 |
| New search, Wave 9 evaluation | 118 / 25 / 73 | +73 ± 45 | H1 |

Each new switch, 400 games at most per row, default against the same search with that switch off:

| Switch off | W / D / L (default's view) | Elo | Verdict |
|---|---|---|---|
| SEE | 89 / 25 / 40 | +115 ± 53 | H1: keep |
| Capture history | 154 / 64 / 182 | −24 ± 31 | inconclusive; again with the final default: 166 / 62 / 172, −5 ± 31: keep |
| Razoring | 169 / 49 / 182 | −11 ± 32 | inconclusive: keep |
| Recapture extension | 180 / 52 / 168 | +10 ± 32 | inconclusive: keep |
| Pawn on the 7th extension | 177 / 45 / 178 | −1 ± 32 | inconclusive: keep |
| Logarithmic reductions | 183 / 53 / 164 | +17 ± 32 | inconclusive: keep |
| Null move verification | 169 / 62 / 169 | 0 ± 31 | inconclusive: keep (zugzwang safety) |
| Checks in quiescence | 120 / 39 / 167 | **−50 ± 36** | **H0: turned off by default** |
| Evaluation cache | 191 / 51 / 158 | +29 ± 32 | inconclusive: keep |

Checks in quiescence cost more time than they found at 60 ms per move. With it off, the final
default beat the same search with it on 205 / 42 / 153, +45 ± 33 (H1). It stays a switch in the
Lab, off.

## 5. Book

- The named book grows from 500 to **951 lines**: the first 500 unchanged, then up to 500 main
  lines (no gambits, 4 to 20 plies) from 40 big opening families with quotas, each copied verbatim
  from the bundled CC0 lichess opening data. The quotas ran out of candidates at 951.
- Lines named after a player are credited to them (44 surnames, role "named"): 486 named,
  53 played, 7 creator, 405 without a credit.
- **Every line carries the engine's evaluation** after its last move (depth 10, one thread, White's
  point of view; a new sixth column). 656 lines are **sound**: within ±0.50 and not a creator's
  trick line. The Bongcloud shows why the second rule exists: a depth-10 search rates it only
  −0.28, because the evaluation does not punish a king that gave up castling in the opening.
- Max plays only sound lines, up to 16 plies; the book plan in the Lab has the same choice.
- The generator is an ignored test (`cargo test --release --lib build_named_book -- --ignored`)
  and gives the same file every time.

## 6. The engine for other chess programs

`chessforge-engine` is the internal engine as a separate UCI program, so it can be loaded in other
chess GUIs or match runners (standard chess only):

```
cd src-tauri
cargo build --release --bin chessforge-engine --features engine-bin
```

It answers `uci`, `isready`, `setoption` (Hash 1–512 MB, Threads), `ucinewgame`,
`position startpos|fen … moves …`, `go` (wtime, btime, winc, binc, movestogo, movetime, depth,
nodes, infinite), `stop`, `quit`, plus `go perft N` (divide) and `bench [depth]` (the node
signature: any change to the search changes it; `bench` = 627 656 nodes at depth 8). The `info`
lines are printed when the search ends, not during it. It consults the endgame tables, prints
`info depth … score cp|mate … pv …`, and a `bestmove … ponder …`. The app build is unchanged: the
program only builds with the `engine-bin` feature.

## 7. Lab additions

- **Pentanomial count** in SPRT matches: pairs scored 0, ½, 1, 1½ and 2, and the Elo margin from
  pairs (honest when openings repeat).
- **Nodes per move** in matches, leagues and SPSA: every move gets the same search whatever the
  machine is doing.
- The book plan has a new choice, **sound lines**.

## 8. What was not done

From the list of 100 ideas, these were not done in this wave, and why:

- **Core speed** (bitboards, magic bitboards, make/unmake, incremental evaluation): the engine plays
  on any board the app can describe (custom sizes, hex, fantasy pieces); bitboards would need a
  second engine for 8x8. Not started.
- **Forge Net** (NNUE with an incremental accumulator, training from self-play): the small net from
  Wave 5 is unchanged. A real NNUE needs millions of labelled positions and a trainer.
- **Syzygy** tables: the app has its own small endgame tables; Syzygy files are large downloads
  (networking is opt-in only), so they were not added.
- **Search**: cuckoo upcoming-repetition detection, multi-cut, mate killers: not done.
- **Tuning and statistics**: most of section E and F beyond the pentanomial count and fixed nodes.
- **Diagnostics and UI**: "why not this move", most of section G and J.
- **Human style** (section I): unchanged.
