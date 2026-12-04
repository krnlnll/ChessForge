# Wave 7 report: Engine Lab, study tools, challenges, security, look and feel

Ideas from the 33-idea list (all except 23), plus 66–80, 86, 87, 89–94, 98, 106–122
(except 113), 144 and 147, a personal challenge for each new feature, a security pass, and
the Engine Lab (the "mind map" section for the engines). Rust tests: 151 pass, 4 ignored
(benchmarks for CI). UI tests: 17 pass. Each part below was checked in the real app over
WebView2 remote debugging with a clean console, unless "Not verified" says otherwise.
Nothing new goes online, and there is no telemetry.

## Declined

- **Live screen overlay with best-move arrows** (reading the screen of another program
  while you play and drawing the engine's move over it). Declined: during online games it
  is cheating, and no setting can make it safe. What exists instead is idea 108: read a
  position from a picture or a webcam frame, then study it in the app.

## Not done

- **Idea 13, bitboards.** The core uses one board representation for every variant
  (custom pieces, hex, 2 v 2). Bitboards for plain 8 × 8 chess would mean a second move
  generator to keep in step. The search is instead faster through the Lab switches (below).
- **Idea 92, simultaneous exhibition over LAN.** Each app holds one LAN game link at a time;
  a simul needs many at once. Its personal challenge was removed so nothing promises it.

## 1. Engine Lab (its own section)

- A rail entry opens a workspace laid out like a note vault: folders on the left, notes in
  tabs, a live graph of the engine's parts in the centre, and an inspector on the right.
- Search switches you can turn on and off and measure: principal variation search, aspiration
  windows, late move reductions, null move, futility pruning, skipping losing captures in
  quiescence, check extensions, smart time use. Also Lazy SMP over a shared table, and
  best-reply search for 3+ players.
- Benchmark at depth 8: 1.3 M nodes in 2.8 s with the switches, against 35 M nodes in 49.7 s
  with the classic search. Auto-tune picks the fastest set.
- **Texel tuning** fits the evaluation weights to the standard games stored on this computer
  (`s7-lab-*.png`); it can only lower the error (test `texel_tuning_never_raises_the_error`).
- Performance block: start-up time and memory per version, measured locally.
- A CI workflow (`.github/workflows/bench.yml`) runs the tests and the benchmark.

## 2. Engines

- Endgame tablebases KQK and KRK built in memory; longest mates 19 and 31 plies, as in theory.
- XBoard/CECP engines, and Fairy-Stockfish variants through `UCI_Variant`.
- Options per engine: thinks on your time (ponder), feels the clock (plays like a person
  when low on time), changes style with the score.
- The engine's own opening book per variant, grown from self-play ("Variant balance").
- Analysis shows the plan in words (`planMate`, `planCastle`, …).

## 3. Study

- Six 19th-century classics with our own notes; open them or guess the winner's moves.
- Level exam (11 positions, rough rating estimate), Human or engine?, weekly study plan from
  your weakest phase, clock statistics, engine comparison.

## 4. Challenges

- A drawer with about 47 personal challenges, one per feature, counted locally, and a
  weekly challenge drawn from the week number (the same for everyone, no server).
- Every challenge has a real counter: the app counts its own events (wins, exams, engine
  types), and the UI may report only whitelisted features.

## 5. LAN

- Swiss tournament directed from one computer (port 47801), players join by address.
- Emotes (rate-limited) and voice chat straight between the two computers (WebRTC, no
  STUN/TURN servers).

## 6. Security pass

- **SVG sanitizer** rewritten: removes `script`, `style`, `foreignObject`, `iframe`,
  `object`, `embed`, event handlers (quoted or not), links that leave the drawing
  (`javascript:`, `data:`, `http(s):`, entity-encoded), `url(...)` that is not `#id`,
  `set`/`animate` that rewrite links, comments and doctypes. Test covers each trick.
- **Mod paths**: piece art, piece-set art and avatars may not be absolute or contain `:`
  (a Windows drive), besides `..`.
- **Zip imports** (mods and backups): the size written in the zip header can lie, so the real
  bytes read are now capped too.
- **Bug found and fixed**: video export (Wave 6) could never be saved, because the save
  command only accepted `.png` and `.gif`. It now accepts `.mp4`, `.webm` and `.svg` too.
- Checked and already sound: LAN line limits (64 KB), Swiss limits (4 KB lines, 32 players),
  voice signals (kind whitelist, size cap), signed updater, CSP.

## 7. Look and feel (106–122, 144)

| Idea | What | Checked live |
|---|---|---|
| 106 | Animated pieces (slow breath, off with reduced motion) | animation running |
| 107 | 3D surroundings: park, night, café | `s7-3d-park.png`, `s7-3d-night.png`, `s7-3d-cafe.png` |
| 108 | Position from a picture or webcam (local silhouette matching) | the start position drawn by the app read back exactly |
| 109 | Capture sparks | 14 sparks on exd5 (`s7-burst.png`) |
| 110 | Theme editor → mod, with a live contrast ratio | `s7-theme-editor.png` |
| 111 | Piece set generator → mod (3 styles) | `s7-piece-gen.png` |
| 114 | Printable poster (PNG A4 300 dpi or SVG) | `s7-poster.png` |
| 115 | Interface zoom 75–200 % | setting applied |
| 116 | Configurable shortcuts, with clash warning | Alt+3 toggled 3D |
| 117 | Hex keys Q E A D Z C, `I` reads the position | — |
| 118 | E-ink theme (no motion, no shading) | — |
| 119 | Video with subtitles, hex boards included | — |
| 120 | Cinema cameras (swing, overhead, follow, orbit) and soft generated music | — |
| 121 | 3D photo mode (double resolution) | button present |
| 122 | Wallpaper at screen size | 842 KB PNG generated |
| 144 | `mods/fantasy`: 20 original pieces, 2 boards using all of them | `s7-fantasy.png`, test |

## 8. Design

- Command palette (Ctrl+K) with every drawer, view toggle and game action (`s7-palette.png`).
- Side cards can be moved up or down and pinned; focus mode; table mode turns the top player.
- End-of-game summary (`s7-summary.png`), move hover previews (`s7-hover.png`), engine
  badges, check pulse, settings search and reset (`s7-settings-search.png`).
- Board squares are built once per board shape; Lab, Mods and picture reading load on demand.
- `docs/DESIGN_TOKENS.md`, and `ui/contrast.test.ts`, which found that the "Neon grid" board
  had almost no contrast between squares (1.16:1); fixed.

## Not verified

- **Voice chat and the Swiss tournament** need two computers on a network; only unit tests
  and a single-machine loop ran.
- **Webcam capture** was not run (no camera on the test machine); reading from a picture was.
- **Picture reading of real photos**: checked on boards the app draws itself. Photos of
  books or other programs' boards with other piece styles will be less accurate; the app
  says how sure it is and always opens the result in the editor first.
- Saving files through the save dialog (poster, wallpaper, photo, theme and set mods) was
  not clicked through, because the dialog is native; the files' content was generated and
  checked in the page, and mod saving is covered by Rust tests.
