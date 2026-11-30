# Wave 4 report: Duck Chess, Bughouse over LAN, rule editor, brain map, updates from krnlnll/ChessReleases

Every part: Rust tests (118 pass, 2 ignored), UI tests (10 pass), production build clean,
and a live run of the real app over WebView2 remote debugging with a clean console. Each
part is its own commit, pushed to `krnlnll/ChessForge`.

## Part 1: Duck Chess (humans only)

- Core (`core/rules.rs`): `Position.duck` + `duck_due`. A piece move is the first half of
  the turn; the same side must then place the duck (move `@square`, any other empty
  square). Nothing passes through or lands on the duck (sliders, leapers, castling paths,
  drops). The duck square is part of the position hash (repetitions). Capture-the-king win;
  a side with no move at all wins (Duck Chess rule). Board `mods/variants/boards/duck.json`
  (`"duck": true`).
- Notation decision (taken, not asked): the duck placement is its own ply written
  `@d5`, so a turn reads `1. e4 @e6 d5 @d3`; PGN numbering counts both halves. It is the
  same `@square` style other Duck Chess sites use; the PGN round-trips.
- Humans only: the core refuses engine seats, tournaments and every engine call on the
  board ("This variant is for humans only"); the seat picker shows only people, and hint,
  analysis, review and roundtable buttons are off. External UCI engines are hidden too.
- Clocks: the mover's clock keeps running until the duck is placed (one increment per turn).
- Tests: `duck_chess_two_part_turns_blocking_king_capture_and_pgn`. Live: hotseat game by
  clicks; the duck on g6 blocked Qh5xe8; then the queen took the king. A LAN game between
  two windows, with a clock, gave the same moves and result on both sides.
  Screenshot `s4a-duck-chess.png`.

## Part 2: Bughouse over LAN (4 players, humans only)

- `src-tauri/src/bughouse.rs`: the host's core holds both games and both clocks and checks
  every move; guests send intents and receive their view. Seats: board A White/Black,
  board B White/Black; team 1 = A White + B Black, team 2 = A Black + B White. A capture
  goes to the partner's pocket (Crazyhouse drop rules, promoted pieces return as pawns).
  Both White clocks start when the fourth player sits down; a flag, mate, resignation or a
  player leaving on either board ends the match. Local IP literals only, its own port
  (47810), no servers, no telemetry, off unless LAN play is on.
- UI: LAN drawer → Bughouse (host / join). A waiting room lists the four seats and the
  address to join; then both boards side by side (yours from your side, your partner's from
  theirs) with names, pockets (click a piece, then a square to drop) and both clocks.
- The bughouse board is not offered for normal games, LAN 2-player games or tournaments.
- Tests: partner pocket + drop, wrong board / wrong turn refused, resign, mate on one board
  decides, flag on either board. Live: 4 windows on this PC (host + 3 guests): A's
  capture appeared in D's pocket, D dropped it by clicks, both clocks ran (118.4 s → 117.0 s),
  a seat trying another board was refused, Qh4# on board B ended the match for all four.
  Screenshots `s4b-bughouse.png`, `s4c-bughouse-drop.png`.
- Honest: tested with 4 windows on one PC, not on 4 computers.

## Part 3: visual rule editor (safe catalog, 27 blocks)

- `src-tauri/src/core/custom.rs`: 12 conditions (always, any move, reach squares, reach a
  rank, captures, is captured, N checks, move N completed, hold N of these squares,
  opponent has ≤ N pieces, promotion, castling), 13 effects (win, lose, draw, change side,
  clone the captured piece, extra move, transform, explode, freeze neighbours, remove,
  spawn a piece, forbid squares, fog over squares) and 2 filters (piece kind, team). Rules
  are plain data in the board JSON (`"rules"`), compiled once, run after every move in
  order; there is no scripting. Bad combinations are refused with a reason (shown
  translated in the editor).
- The internal engine plays them through the same move generator and result check (test:
  it finds a "reach e5 = win" move). External UCI engines are refused (variant notice).
- UI: Mods → Board editor → Special rules: add rules from menus, pick squares by clicking
  the board grid, filters, a plain-language line per effect, honest note about the engine.
  Saved with the board in the mod and its .zip.
- Live: painted a small board, built "a pawn reaches e5 → the mover wins" and "on capture →
  change side" with clicks only, saved the mod, played (the captured pawn joined White,
  e5 won "special rule"), exported the .zip, deleted the mod, re-imported it, played again
  with the same result. Screenshots `s4d-rule-editor.png`, `s4e-rule-game.png`.
- Found and fixed on the way: the board editor crashed the debug build when a board had
  standard pieces but no castling king (an old debug assertion).

## Part 4: engine brain map

- `src-tauri/src/engines/internal/brain.rs`: an optional recorder inside the internal
  engine's search: the first 4 plies of the tree, visit counts, latest scores, the best
  line. Cap decision (taken, not asked): **300 nodes by default**, slider 50–800; at most 6
  children per node below the root. Snapshots every 200 ms and at each finished depth.
- Never slows the search: with the map on, the search visits exactly the same nodes and
  picks the same move (test), and took 621 ms vs 623 ms without it at depth 6.
- UI: a "Brain map" card (choose: off, an engine seat, or analysis). Radial node-link
  map: size = visits, colour = score for the side that played it (blue good, orange bad,
  grey even; colour-blind safe pair, validated), the best line glows, is dashed and labelled
  with its moves, and flows while the engine thinks. Honest tooltip: it is a classical
  alpha-beta search tree, not a neural network; for external UCI engines the map is built
  only from the lines they report.
- Live: Forge Max (3 s per move) on Black: the map grew to the cap and its best line changed
  as depth rose (Nc6… → d5 exd5 → d6 Nc3 d5 exd5); analysis map works too. Long tasks in
  the page were the same with the map off (174/64/57 ms) as on (72/59/91 ms), so the map adds
  no visible stutter. Screenshot `s4f-brain-map.png`.

## Releases repo: krnlnll/ChessReleases

- Checked first: the repository exists as **`krnlnll/ChessReleases`** (capital S; GitHub names
  ignore case, so it is the same repository), public, no releases yet.
  `krnlnll/ChessForgeAPP` exists but is **empty** (no Android source).
- Auto-update (Tauri's official updater, free): off by default; Settings → Data → "Check
  for updates". It reads only
  `https://github.com/krnlnll/ChessReleases/releases/latest/download/latest.json`, verifies every
  download against the public key in `tauri.conf.json`, installs and restarts. The old
  free-text repository field is gone; the web view no longer calls api.github.com (CSP
  tightened).
- Signing key: generated on this PC into `%USERPROFILE%\.chessforge-signing\` (outside
  the repository); only the public key is in git.
- CI: `.github/workflows/release.yml` (on a `v*` tag): tests, Windows NSIS build, signs
  with the key from repository secrets, publishes installer + `.sig` + `latest.json` to
  krnlnll/ChessReleases Releases. Steps and secrets in `docs/DISTRIBUTION.md`.
- Verified: a local signed release build produced the installer and its `.sig`; checking
  it with `minisign-verify` (the library the updater uses) against the public key in
  `tauri.conf.json`: genuine installer accepted, the same file with one bit changed refused.
  In the app, "Check now" reached the endpoint and reported that no release is published
  yet.

## Open items (need you)

1. Add the three secrets in krnlnll/ChessForge (see `docs/DISTRIBUTION.md`): the private
   key and its password from `%USERPROFILE%\.chessforge-signing\`, and a fine-grained token
   for krnlnll/ChessReleases only. Keep a copy of the key in a password manager.
2. The Android APK cannot be published yet: krnlnll/ChessForgeAPP has no source. When it
   does, its own workflow should upload the signed APK to the same ChessReleases release.
3. The CI workflow has not run on GitHub yet (it needs the secrets and a version tag).
