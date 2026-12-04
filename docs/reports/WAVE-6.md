# Wave 6 report: new ways to play, viewing, accessibility and your data

Ideas 1, 5, 8, 9, 38–41, 43, 44, 46, 48–50. Rust tests: 136 pass, 2 ignored. UI tests: 14
pass. Release build: MSI and NSIS installers built. Each part below was checked in the real
app over WebView2 remote debugging, with a clean console, unless the "Not verified" section
says otherwise. Nothing new goes online, and there is no telemetry.

## 1. Hex Three (3 players)

- New mod `mods/hex-three/`. It has six original hex pieces and one board: a hexagon of 169
  cells (radius 7) with three armies, Ember, Tide and Moss.
- The core learned hex boards (`"hex": true`, axial coordinates, six neighbours). Each team
  has a `turn` (steps of 60°), and each team's army is the same army rotated.
- Pawns step to either forward cell and promote on the far edge. Capturing a king puts that
  player out, and the last one standing wins.
- Hex boards refuse pieces with square symmetries.
- The 2D board draws real hexagons, and the 3D board draws hex cells.
- Live: three players moved; the board showed 169 hexagons (`s6-hex3.png`).

## 5. Card Chess

- New board `cards`: each turn the side to move holds a card drawn from the position itself,
  so the same position always gives the same card. The cards are:
  - Calm (no effect)
  - Double move (not after giving check)
  - Freeze
  - Pawn rush
  - King sprint
- The card shows as a chip next to the player, with its rule in the tooltip
  (`s6-cards.png`).

## 8. 2 v 2 on one board

- In Play → seats, the "2 v 2" toggle gives every side a partner. The two players of a side
  take turns: the first plays the side's moves 1, 3, 5… and the partner plays the others.
  People and engines can mix.
- These games are not rated and do not feed teaching or rival memory.
- Live: me plus an engine partner against two engines. White's seat alternated
  me → partner → me (`s6-2v2.png`).

## 9. Special squares (lava, ice, portals)

- Two new rule effects: `teleport` (portal) and `slide` (ice). Lava is the existing
  `remove` effect on `reach`.
- The rule editor has one-click Lava, Ice and Portal buttons, and a square picker for the
  portal exit.
- The board draws each special square with its own colour and mark, and a tooltip.
- Live: a knight that stopped on the portal f3 came out on f5 (`s6-specials.png`).

## 38. Split screen

- Settings → Board → Split screen adds a second board beside the game. You try your own line
  there, and the game is not touched.
- That board has Analyse, Play best, take back one move, and back to the game position.
- It is off in LAN games, fog of war, blindfold and lessons.
- Live: Analyse suggested d5, at depth 5 (`s6-split.png`).

## 39. Cinematic replay

- In the moves card, "Cinematic replay" plays the game from the start on the 3D board, with
  the camera following each move. Live: `s6-cinema.png`.

## 40. Video export

- In the moves card, "Video" records the game in real time.
- A short test recording picks a format that really works on this computer: MP4 first,
  otherwise WebM.
- Live: WebView2 here accepts MP4 above about 600 px but gives no data, so the app chose
  WebM. The recording made a valid 15 KB WebM file.

## 41. Themes that follow the time of day

- Four backgrounds change by themselves: dawn, day, dusk and night.
- Also new: a "Maximum contrast" preset for both the background and the board.
- Live: at 21:30 the app showed the night sky.

## 43. Read the board aloud

- Alt+B reads the whole position: whose turn, check, the card, and every team's pieces by
  type.
- An option says each move aloud.
- Only voices installed on this computer are used. Online voices are skipped, because they
  would send the text to a speech service.
- Live: three local Spanish voices were found, and Alt+B spoke.
- Fixed during the check: the first call came before Windows had loaded its voices.

## 44. Desktop widget

- Settings → View → "Open the desktop widget" opens a small window that stays on top, with
  the exercise of the day. Your game in the main window is not touched.
- When all your exercises are solved, the widget replays solved ones, so it is never empty
  while puzzles exist.
- Live: `s6-widget.png`.

## 46. macOS and Linux in CI

- `release.yml` is now a matrix: Windows, macOS (one universal build) and Ubuntu 22.04.
- The macOS build is not notarised, because that needs a paid Apple account.

## 48. Sync between your computers (no cloud)

- You choose a folder that both computers can see. Each computer writes its games to
  `ChessForge-sync/<device>.json` and adds the games from the other computers' files.
- Duplicates are skipped by time, board and moves.
- Sync runs by hand, or by itself at start, every 15 minutes and after each game.
- Live: one game was added from a simulated second computer, and the duplicate was skipped.
  A second sync added 0.

## 49. Scheduled automatic backups

- Daily or weekly, into a folder you choose, keeping the newest N copies.
- Only ChessForge's own `chessforge-auto-*.zip` files are ever deleted.
- Live: "Back up now" wrote the zip (`s6-keeper.png`).

## 50. Release notes in the app

- The update banner can show what the update brings.
- After a version change, a "What's new" banner appears once. Settings → About lists every
  version.
- Live: `s6-whatsnew.png`.

## Also fixed

- The engine warning on boards with 3 or more players showed in English in the Spanish UI.
  It is now translated.

## Not verified / not done

- **35 Donations:** not built. I need your Ko-fi (or similar) address. I am not going to
  invent one.
- **46:** the macOS and Linux jobs have not run yet. They run when a `v*` tag is pushed.
  Linux needs the system packages listed in the workflow.
- **48:** there is no direct LAN sync. Sync works through a folder you choose: a USB stick,
  a network share, or any folder another program keeps in step.
- **1:** the internal engine's three-player search on hex is shallow (weak opponent). Hex cells on the 3D board were not checked live (only 2D).
- **40:** the video draws hex boards as a square grid, not as hexagons. MP4 depends on the
  computer; WebM is the fallback.
- **49:** backup file names use UTC time.
