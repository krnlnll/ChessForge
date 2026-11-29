# Phase 2 report — play depth

Status: **done and verified** (Rust 50 tests passing, UI 10 tests passing, live click-through).

## What landed

| feature | where |
|---|---|
| 2a pre-moves | `app.rs::premove_targets` (core hints), `ui/App.tsx` (queue / fire / discard), `ui/Board.tsx` (`legal` prop) |
| Variant rule hooks | `core/descriptor.rs` (`goalSquares`, `checksToWin`, `atomic`, `castling: "fixed"`, `randomBackRank`, `drops`), `core/rules.rs` (`variant_winner`, `illegal_after`, atomic explosions, fixed castling, drop moves, hands, check counter, hashing), `core/game.rs`, `core/notation.rs` (O-O for fixed castling, `P@e4`, Shredder-FEN, crazyhouse `[hand]` FEN), `core/setup.rs::shuffle_back_rank` |
| Engine support | `engines/internal/mod.rs` (variant terminal scores, unified legality, drop-safe history table), `engines/internal/eval.rs` (`variant_terms`: checks given, distance to the hill, pieces in hand) |
| Variant boards (data mod) | `mods/variants/` — King of the Hill, Three-check, Atomic, Chess960, Crazyhouse |
| UI | goal squares on the board, check counter per player, clickable hand (pocket) per player for drops, translated names/descriptions/reasons |

## Definition of done — how each item was verified

- **Pre-moves**: live — Human vs engine with a 2.5 s delay: after 1.e4, d2-d4 was queued during Black's turn; when the engine answered (1…e6) the core accepted 2.d4 and the queue cleared. A queued move that is no longer legal is dropped with a toast (the check uses the core's legal list).
- **King of the Hill**: Rust test (Kd4 wins; engine finds Kd4/Ke4 in one); live — e3 e6 Ke2 Ke7 Kd3 Kd6 Kd4 → “Ganan Blancas — rey de la colina”, hill squares drawn.
- **Three-check**: Rust test (counter 1→2→3, win on the third, hash changes); live — counter shows 1/3 after Qh5+.
- **Atomic**: Rust tests (capturer + victim explode, kings cannot capture, capture next to the enemy king wins, a capture that would explode your own king is illegal); live — e4 d5 exd5 leaves 30 pieces.
- **Chess960**: Rust tests — all 960 setups distinct and valid (bishops on opposite colours, king between rooks, mirrored), #518 is the classical setup, fixed castling reproduces classical perft (197 281 from the start, 97 862 kiwipete depth 3), b1-king castles both ways onto c1/d1 and g1/f1; live — four new games gave four different back ranks with Shredder-FEN castling.
- **Crazyhouse**: Rust test — published perft from the start position (197 281 at depth 4, **4 888 832** at depth 5), captured pieces join the hand, no pawn drops on the first/last rank, `P@e6` SAN, incremental hash includes the hands, promoted pieces return as pawns; live — clicked the pocket pawn, 33 drop targets appeared, clicked e6 → `P@e6`; and the engine played Crazyhouse against a human.
- **Engine on every variant**: Rust test — the internal engine plays 40 plies of each variant without an illegal move.

## Honest limits / open decisions

1. **Variants are 2-player and internal-engine only** (the variant notice is shown; UCI engines are rejected by the core).
2. **Chess960 castling is done by dragging the king onto its own rook** (the standard 960 convention; the move is stored as king-to-rook).
3. **Rematch in Chess960 replays the same setup**; a new game draws a new one.
4. **Crazyhouse drops are click-to-drop** (pick a piece in the hand, then a square); dragging from the hand is not implemented.
5. Atomic follows the common rules (kings may stand next to each other; no “atomic check” concept beyond normal attacks); Three-check counts checks given by the mover.
6. Engine strength in variants is modest: eval terms are simple (checks given, distance to the hill, hand material), and Crazyhouse's branching factor makes the search shallower.

No new third-party code or data (CREDITS.md unchanged).
