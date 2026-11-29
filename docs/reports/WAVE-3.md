# Wave 3 report: resume + engines, book, multi-board, God Mode, admin code, guide, ads

Every part: Rust tests (108 pass, 2 ignored), UI tests (10 pass), production build
(`npm run build` + `cargo build`) clean, and a live run of the real app over WebView2
remote debugging with a clean console. Commits are pushed to `krnlnll/ChessForge`.

## Part 0: resume

Left over from wave 2: clicking to move on the optional 3D board was not verified.
Verified now by projecting square centres through the component's camera and clicking
them: `e4 Nf6` were played by clicks. Found and fixed: the camera framed the board too
tightly (edges cut off). Screenshot `docs/screenshots/s3f-3d-board.png`.

Still waiting for your decision (stop conditions of wave 2): Duck Chess, Bughouse over
LAN, the visual rule editor, auto-update (needs your signing key and release URL).

## Part 1: engine strength ladder

- `mods/engine-ladder/`: 12 internal-engine presets, pure data: Dice (random), Goldfish
  and Reckless (dummy), Rookie and Wall (beginner), Weekend player and Gambiteer (casual),
  Club member and Attacker (club), Expert and Technician (strong), Forge Max (max). They
  differ in style (evaluation weights and how a move is chosen), not only in time.
- `EngineSpec` gained `tier` and `description`. The seat picker shows a "Strength ladder"
  group sorted by tier with an approximate Elo and the description; the hint says the Elo
  is the engine's strength setting, not a measured rating. Dice shows no Elo.
- Test `engine_ladder_is_ordered_and_weak_loses_to_strong`: Club member vs Dice and
  Expert vs Goldfish over 4 games each (colours alternate). Live: Forge Max mated Dice in
  19 moves.

## Part 2: default opening book

- `src-tauri/src/book.tsv`: 20 main lines (Ruy López Chigorin, Italian Giuoco Pianissimo,
  Scotch Classical, Petrov Classical Attack, Najdorf English Attack, Dragon Yugoslav,
  French Winawer Advance, Caro-Kann Classical, Scandinavian Mieses, Pirc Classical,
  QGD Orthodox, QGA Classical, Slav Czech, London System, Nimzo-Indian Normal, Queen's
  Indian Fianchetto, King's Indian Orthodox Classical, Grünfeld Modern Exchange, Catalan
  Open Classical, English Four Knights) copied **verbatim** from the bundled lichess
  `chess-openings` data (CC0). A test checks every row exists verbatim in `eco.tsv`,
  replays legally and is named in the same ECO family. The list is a selection of widely
  played main lines, not a computed ranking.
- Engines with "use book" follow a named line first (by position, so transpositions
  count), then the personal book learned from your games, then think. The opening trainer
  still drills only your personal book. Ladder presets above "dummy" use the book.
- Opening explorer tags book moves with ECO + name. **Database → Opening book** edits
  the list (add/remove/restore); illegal lines are refused with the move number.
- Live: Expert vs Technician followed 19 plies of the Dragon Yugoslav line (B78).
- `CREDITS.md`: row for the book (same CC0 data set).

## Part 3: add engines easily

- **Engines → Clone** on any engine or mod preset copies it into the form to tweak and
  save; description and max-depth fields added; a how-to line explains both ways (UCI
  binary or clone). Documented step by step in the developer guide (section 4).
- Live: cloned Expert as "Mi experto", added your Stockfish (detected "Stockfish 18",
  UCI_Elo limit) by path, played a game between them and a 3-engine tournament.

## Part 4: many games at once

- `src-tauri/src/boards.rs`: the open game is the session; other games are parked
  tiles (up to 9). A parked game whose turn belongs to an engine keeps playing on its own
  thread with its own engine host; human turns wait. Opening a tile swaps it in. LAN games
  cannot be minimised.
- UI: grid button in the top bar → **All boards**: small read-only boards with names,
  status and plies; click to open full size, **New board**, close (×).
- Test `parked_engine_games_keep_playing`. Live: 4 boards; two engine boards went
  6→13→22 and 11→21→36 plies while board 2 was opened, e4 played by clicks, the engine
  replied, and the grid was shown again. Screenshot `s3a-multiboard.png`.

## Part 5: tournaments with games in parallel

- `TournamentConfig.concurrency`: games of a round run on up to N threads, each with its
  own engine instances (UCI engines start one process per game). Round robin and gauntlet
  run all pairings in parallel; Swiss runs each round in parallel; knockout runs a round's
  matches in parallel (games inside a match stay in order). Standings update as each game
  ends; every game keeps its own PGN file.
- Cap decision (taken, not asked): **off by default**; when switched on, the default is
  half the CPU threads clamped to 2..4, and the slider goes up to the CPU-thread count
  reported by the OS (max 16). Over-subscribing only makes each game think slower.
- Running tournament games show as dashed tiles in **All boards**; clicking one watches
  that game. Test `concurrent_games_overlap_only_when_asked` (overlap with 3, never with 1).
  Live: 6 games with 3 at once took ~20 s; sequential ~55 s. Screenshot `s3b-tournament-tiles.png`.

## Part 6: God Mode, visible

- A **God Mode** card under the game card whenever an engine plays: pause/resume engines,
  pick and force the next move for the side to move (or click its piece while paused),
  lock/unlock manual intervention. Locked without the admin code, with a button to enter it.
- Running tournaments: the watch card has God Mode too: pause/resume all games, lock, force
  the next move of the watched game. The core keeps each game's legal moves and refuses an
  illegal forced move with a clear message (found and fixed during the live test: it used
  to be dropped silently).
- The core checks the admin unlock on every override. Live: wrong code refused; forced a3
  in a Forge Max mirror game; forced 4…Nb4 in a tournament game (in the saved PGN).
  Screenshot `s3c-god-mode.png`.

## Part 7: one global admin code

- The per-install key and its one-time notice are gone. `MTKZ-73D5-MPHC-KC8Q-AGHX-5QPJ`
  unlocks admin tools on every install; only a salted SHA-256 hash is in the code
  (`data.rs`), compared in constant time; case and dashes do not matter. The unlock is
  remembered per profile; **Settings → About → Lock again** removes it.
- Honest note in the code and in Settings: a check that runs on the user's machine can be
  found or patched, so this is a soft unlock, not anti-crack protection.
- Note: your profile is now unlocked (the live test entered the code).

## Part 8: developer guide

- `docs/DEVELOPER-GUIDE.md` (English): AI usage prompt, mod layout, mod.json, pieces and
  movement patterns, capture effects, boards and every variant flag, engine presets with
  the exact Elo→strength formulas, UCI protocol details with a minimal UCI engine, where to
  add a Rust backend, themes, piece art, personalities and phrase kinds/placeholders,
  opening-book lines, tournaments/multi-board/God Mode, recipes, a sharing checklist.
- In the app: **Settings → Developers and mods**: read it (small Markdown reader, no HTML
  injection) or **Save as .md**. Test `the_guide_documents_every_schema_key` fails if a
  JSON key of pieces, patterns, boards, teams, engines, themes, book lines, mod.json or
  personalities is missing from the guide. `mods/README.md` now points to the guide.
- Live: reader shows 12 sections, 10 tables, 10 code blocks; the saved file is identical to
  the repo file. Screenshot `s3d-dev-guide.png`.

## Part 9: promo slot and ads

- A small card at the end of the side panel (never over the board; hidden in
  presentation/streamer modes with the panel). Default **house ads**: four ChessForge
  promos (texts in en/es) that open the matching drawer, plus your own images from
  `%APPDATA%\dev.chessforge.app\ads\` listed in `ads.json`
  (`[{"image","alt","link"}]`, PNG/JPG/WEBP/GIF/SVG up to 1 MB, links only http/https and
  opened in the browser on click). Rotates every 30 s. No network, no tracking (live
  check: zero external requests).
- **Online ads** (opt-in): off by default; switching on asks with a privacy notice every
  time; shows the provider page you enter (https only) in a sandboxed frame. This is the
  only part that breaks the no-network default and the settings say so. The CSP now allows
  `frame-src https:` for that frame only.
- Honest note: house ads earn money only if you sell the space to sponsors; online ads earn
  only with a provider account you set up. No ad SDK is bundled.
- Live: rotation through 4 house ads + your ad, bad entry reported, decline keeps house
  ads, accept shows the notice and the sandboxed frame, back to house removes it.
  Screenshot `s3e-house-ad.png`.

## Not verified / limits

- Online ads were checked with a placeholder address, not a real ad provider.
- LAN, multi-board and parallel tournaments were run on this one computer.
- Tournament tiles show the latest move of each running game; with many games at once the
  move-by-move banter in the watch view follows only the watched game.
- The Elo numbers of the ladder are the engine's strength setting, not ratings measured
  against people.
