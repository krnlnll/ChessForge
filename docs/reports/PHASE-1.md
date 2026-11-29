# Phase 1 report — high-impact core

Status: **done and verified** (build, tests, live click-through over WebView2 remote debugging).

## What landed

| feature | where |
|---|---|
| 1a i18n + Spanish | `ui/i18n.ts`, `ui/locales/en.json`, `ui/locales/es.json`, every component; language picker in Settings → Language |
| 1b clocks | `src-tauri/src/clock.rs` (Fischer, simple and Bronstein delay, flag, pause, engine budget), `core/rules.rs::can_mate`, `core/game.rs::timeout`, `app.rs` (`set_clock_running`, `time_presets`, clock in `new_game`), `ui/clock.tsx` |
| 1c position editor | `src-tauri/src/core/setup.rs` (build + validate, castling candidates), `app.rs` (`setup_of`, `setup_from_fen`, `setup_check`, `setup_start`), `ui/editor.tsx`; opened from the Game card |
| 1d post-game review | `src-tauri/src/review.rs` (classification, sacrifice detection, cache key), `data.rs` (`reviews` table), `app.rs` (`review_game` with progress events, `cached_review`), `ui/review.tsx` |
| 1e rematch + random colours | `app.rs::rematch`, end-of-game card in `ui/review.tsx` |

## Definition of done — how each item was verified

- **i18n**: `ui/i18n.test.ts` fails on missing keys, mismatched placeholders between `en`/`es`, unknown `t()` keys, or hardcoded JSX text/attributes. Live: Settings → Language → Español translated the whole shell, drawers, status, players and errors immediately (`docs/screenshots/p1-spanish.png`).
- **Clocks**: unit tests for increment, simple delay, Bronstein refund, flag-before-increment, pause, budget bounds, and flag → win / draw vs insufficient material. A real-time test plays two internal engines at 2 s + 50 ms for up to 120 plies and asserts neither flags (passes in ~7 s). Live: a 0:30 game — the engine answered within budget, the human clock ran down and the core declared “Ganan Negras — por tiempo” (`p1-clock-flag.png`).
- **Position editor**: Rust tests for round-trip of the start position, building a known endgame and playing legally from it, and rejecting no king / two kings / pawn on the back rank / side not to move in check / bad castling / bad en passant. Live: built Kc8 Pc7 Rd1 vs Ke7 Rb2 by dragging from the palette, a second king was rejected with a translated message, dragging a piece off the board removed it, “Start from here” started the game and Re1+ was answered by the engine (`p1-editor.png`).
- **Review**: Rust tests for the thresholds and for a real game (scholar's mate: 3…Nf6 = Blunder, Qxf7# = Good, final eval = mate). Live: reviewed the game, “Nf6??” shown in the move list and on the board, the graph point jumped to ply 6, the counts table rendered, and the cached review was returned on request (`p1-review.png`).
- **Rematch**: live — after 1.f3 e5 2.g4 Qh4#, Rematch with Random colours on started a fresh game; a core call confirmed seats swap (human/engine → engine/human) without random.
- Test totals: Rust 40 passed (2 ignored as before), UI 10 passed; `npm run build` clean; no console errors during the sessions.

## Honest limits / open decisions

1. **Clocks are 2-player only.** 4-player boards play untimed (the picker says so).
2. **Timeout draw rule is simplified**: a lone king or king + one minor piece cannot mate; everything else can (FIDE's “any legal sequence” rule is stricter).
3. **Review is a heuristic**: the reference is the internal engine at a fixed time per position (default 250 ms, Settings → Gameplay). Thresholds on win-probability loss: inaccuracy ≥ 5 %, mistake ≥ 10 %, blunder ≥ 15 %; Miss = had ≥ 75 % and fell below without losing; Brilliant = sound sacrifice that is still best. The UI states this.
4. **Spanish is neutral Latin-American with “tú”**, not voseo; mod-provided names stay as their authors wrote them.
5. **Rematch swaps colours by default**; “Random colours” draws them in the core.
6. Strings that come from the Rust core are translated through a lookup (`errorText`, `reasonText`); an unknown new core message would show in English until a key is added.

No new third-party data or libraries in this phase (CREDITS.md unchanged).
