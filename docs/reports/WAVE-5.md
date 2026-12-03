# Wave 5 report: engines and AI (ideas 11–20) + analysis power and style

Each part has Rust tests (131 pass, 2 ignored) or UI tests (12 pass). Each was also checked
in the real app over WebView2 remote debugging, with a clean console. Everything runs on
this computer: no new network access, no telemetry, nothing bundled.

## Analysis power and style during a game (default = the analysis as it was)

- Analysis card: **Analysis power** (Maximum, which is the default, or Level 2200 / 1800 /
  1400 / 1000 / 600) and **Analysis style** (Neutral, which is the default, or
  Aggressive, Defensive, Positional, Romantic, Magnus / Fischer / Kasparov / Capablanca).
  Both can be changed at any moment of a game. The arrows, the best and worst move, the line
  and the eval bar all follow the choice.
- Power caps depth and positions like an engine of that ELO, but without its deliberate
  mistakes, so the arrows show what that level would find.
  - Live, same position: Maximum reached depth 4–6 (~410k positions); 1000 reached depth 3
    (861 positions); 600 reached depth 1.
- Style judges positions with that style's evaluation weights. An external UCI engine
  analyses neutrally, and the card says so.

## 11. Your double

- `mirror.rs` builds an engine from your own stored games (standard chess, one human seat):
  - It replays the moves you chose in each position you reached (your moves only, first 40
    plies), weighted by how often you chose them.
  - Everywhere else it plays at your estimated rating, with the human-like picker and
    evaluation weights nudged by your habits (captures, checks, castling, pawn moves, early
    queen).
- UI: Play → Your double. Build from my games shows games, positions, rating and habit words.
  Then Play against your double.
- Honest note in the UI: it copies habits, not your thinking.
- Test: replays your moves in proportion (e4 twice as often as d4), never the opponent's
  moves, and gives neutral weights with no games.
- Live: built from the 1 qualifying game in this database (20 positions, "attacker"), and a
  game started with "Your double, 1900, imitate".

## 12. Engine reasoning in words

- `engines/explain.rs` turns a move into checked facts about the position: checkmate,
  promotion, wins material / trade, check, castling, fork, attack, saves an attacked piece,
  protects a hanging one, development, centre, "expects …" (the engine's own reply).
- It describes what the move does on the board. It does not claim to read the engine's mind.
- Shown under the best move ("Why: protects the pawn on e4 · expects Bc5") and under every
  engine move ("Why e6: …").
- Test: back-rank mate, free queen, knight fork with check, development, castling, saving
  an attacked knight.

## 13. Rivals that remember you

- Each personality bot keeps, on this computer:
  - your record against it, your streak, the last result and opening, and your favourite
    opening;
  - if you beat it 3 times in a row it "studies" (+100 ELO, up to +300); if it beats you 3
    times in a row it eases off (−100, down to −300).
- It greets you with this at the start of a game. The greeting is translated, and rephrased
  by a local model if one is set up.
- The rivals list shows your record and the adjustment.
- Tests: memory, streaks, the cap, and the greeting in en/es; a won game is recorded through
  the real save path.
- Live, after one loss to Bastión, the second game opened with: "Nos vemos otra vez. Vamos 0
  victorias tuyas, 1 mías y 0 tablas. La última vez te gané yo (apertura: King's Pawn Game)."

## 14. Nightly engine tournaments with Elo

- Tournaments → Nightly tournament: switch it on, then pick the hour, the time per move and at
  least two engines. Run now is also available.
- It runs a round-robin through the normal tournament runner, so results go to the existing
  Elo leaderboard.
- The scheduler thread sleeps until the next check (at most 15 minutes, no busy loop).
- It only runs while the app is open and never wakes the computer. If the app was closed at
  that hour, it runs the next time the app opens that same day.
- Test: local-time maths (UTC−3), once per day, before and after the hour, validation, and
  date names.
- Live: chose Forge Net + Internal and switched it on. Run now started "Nightly 2026-12-02",
  2 games playing at once. Stopped it and switched it back off.

## 15. Forge Net (a small original network)

- `engines/internal/net.rs`: 768 inputs → 32 hidden units → 1 output, trained in Rust with no
  new dependencies.
  - Training data comes from self-play by the internal engine: random first moves, then short
    searches. The target mixes the search score (75%) with the game result (25%).
  - It is saved in the app data folder (`forge-net.bin`, checked when loaded).
  - An engine with "Use Forge Net" blends it 50/50 with the classical evaluation, on plain
    8×8 chess only.
- Honest tooltip: it is tiny, not Stockfish's NNUE, and not expected to be stronger.
- Tests: training lowers the loss, the file round-trips, a damaged file is refused, and an
  engine using the net still finds mate in one.
- Live: 20 games and 3 passes took 8 s (1,968 positions, error 0.023). Create the Forge Net
  engine worked, and it played Forge Net vs Internal.

## 16. Stockfish in the installer: not done (GPL rule). Done instead: find installed engines

- Bundling a GPL engine in the app conflicts with the project rules, so nothing is bundled
  or downloaded.
- Instead: Engines → Engines already on this PC. It searches PATH, Program Files, WinGet,
  Downloads and similar folders for Stockfish, Lc0 and other engines, and adds one with a
  click (UCI handshake, then only the path is saved).
- A button opens Stockfish's official download page in your browser. The opener allows only
  that site.
- Test: finds an engine inside engine-named folders and skips installers, nets, unrelated
  folders and engines already configured.
- Live: the search ran and correctly offered nothing new (Stockfish 18 is already
  configured).

## 17. Cloud commentator: not done (paid, data leaves the PC). Done instead: local commentator

- Analysis → Engine and marks → Commentator. After every move a line goes into the chat:
  - what the move does, how good it was (the review classes), and what was better and why;
  - for example: "Comentarista: Negras jugó Nf6 (Buena): ataca el peón de e4."
- If the user has set up a LOCAL model (the existing localhost-only setting), it rephrases the
  line. It must keep the move names exactly, or the templated line is used.
- Off in LAN, fog of war and Duck Chess, like analysis.

## 18. Adaptive difficulty

- Seat or engine option "Adaptive difficulty". After each engine move, its ELO moves with the
  game: it eases off when it is winning easily (−25 / −60) and tries harder when losing
  (+35 / +80), within 400–2600.
- The player strip shows the current level.
- Honest: it follows the game, not your rating.
- Test: the steps and the limits.
- Live: after a series of weak moves, the engine went 1500 → 1440 → 1380 → 1320 → 1260 as it
  got ahead.

## 19. Brain map in 3D

- 2D / 3D switch on the brain map:
  - depth = distance from the root, angle from each branch's share (as in 2D), height
    fanned out per branch;
  - perspective projection in SVG (no new dependency), far nodes fade, near ones are bigger.
- Drag or use the arrow keys to turn it. It turns slowly while the engine thinks, except
  with reduced motion.
- UI test: distances per depth, the projection and the perspective.
- Live: 300 nodes. Dragging and the arrow keys both turned it.

## 20. Teach the engine

- After an engine move, **Teach the engine a better move** takes it back. You play the move
  it should have made, and it is saved as a lesson for that exact position (one per
  position).
- Engines that play to win use your lessons in your games. They are not used in tournaments
  or by joke engines.
- Engines → Lessons you taught lists them, and each can be forgotten.
- Honest: lessons are not generalised to other positions. Teaching is only available in
  untimed games on this computer.
- Tests: the full flow, the refusals (human move, illegal move, not teaching), joke engines,
  and deletion.
- Live: corrected the engine's e6 to c5 by clicks. The lesson was saved and the game went on.

## Not verified

- A full nightly run left to start by itself at the chosen hour (only Run now was tested).
- The local language model wording for the commentator: no local model was running here.
  Without one, the templated lines are used, as tested.
- How strong Forge Net is compared with the classical evaluation. No rating match was run;
  the tooltip makes no strength claim.

Screenshots: `s5a-analysis-power-style.png`, `s5b-rival-greeting.png`, `s5c-brain-3d.png`,
`s5d-teach.png`.
