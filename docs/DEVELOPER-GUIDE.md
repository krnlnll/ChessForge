# ChessForge developer and modding guide

This one file explains everything you can add to ChessForge without changing its
code: pieces, boards and variant rules, engine presets, external UCI engines,
themes, piece art, roundtable personalities (phrase banks) and opening-book lines.
It also shows where to change the code for a brand-new engine.

It is written to be handed to a person **or to an AI assistant** (Claude Code or any
other). Every field name below is the exact JSON key the program reads; an automated
test in the program fails if a field exists in the code but is missing here.

## 0. Using this guide with an AI

Paste this whole file into the assistant, then ask for what you want. A prompt that
works well:

> You are making a ChessForge mod. Follow the attached guide exactly: JSON keys are
> camelCase, offsets are in the team frame, every file path is relative to the mod
> folder. Make a mod with id `my-mod` that adds: (describe pieces, boards, engines,
> themes, personalities). Output each file with its path, then the `mod.json`.
> Afterwards list how to test it in the app.

Then put the files in your user mods folder and press **Mods → Reload mods**. The
app lists any file it could not read, with the reason, and skips it; a broken mod
never crashes the program.

## 1. Where mods live

A mod is a folder with a `mod.json`. Mods are loaded from, in this order:

1. `mods/` next to the program (the bundled examples: `alien-ufo`, `four-player`,
   `variants`, `engine-ladder`, `roundtable`, `campaign`, `set-kawaii`,
   `set-samurai`, `set-steampunk`).
2. Your user mods folder. On Windows: `%APPDATA%\dev.chessforge.app\mods\` (the
   exact path is shown in the app under **Mods**). In portable mode (a file named
   `portable.txt` next to the program) it is `ChessForgeData\mods` beside it.

```
my-mod/
  mod.json
  pieces/wizard.json
  art/wizard.svg
  boards/wizard-arena.json
  engines/merlin.json
  themes/purple-board.json
  piecesets/kawaii.json
  personalities/merlin.json
  avatars/merlin.svg
```

### mod.json

```json
{
  "id": "my-mod",
  "name": "My mod",
  "version": "1.0.0",
  "author": "me",
  "description": "What it adds",
  "pieces": ["pieces/wizard.json"],
  "boards": ["boards/wizard-arena.json"],
  "engines": ["engines/merlin.json"],
  "themes": ["themes/purple-board.json"],
  "pieceSets": ["piecesets/kawaii.json"],
  "personalities": ["personalities/merlin.json"]
}
```

| key | meaning |
|---|---|
| `id` | unique mod id (lowercase, digits and `-`) |
| `name`, `version`, `author`, `description` | shown in **Mods → Installed** |
| `pieces`, `boards`, `engines`, `themes`, `pieceSets`, `personalities` | lists of JSON files inside the mod folder (all optional) |

Rules: ids must be unique across all loaded mods; every path must stay inside the
mod folder; SVG files have scripts, event handlers and external links removed.
Engine presets and piece sets get the id `<mod-id>:<id>`.

## 2. Pieces

Create `pieces/<id>.json`:

```json
{
  "id": "wizard",
  "name": "Wizard",
  "symbol": "W",
  "art": "art/wizard.svg",
  "value": 450,
  "description": "Knight jump or one diagonal step; converts what it captures.",
  "onCapture": "convert",
  "moves": [
    { "kind": "leaper", "offsets": [[1, 2]], "symmetry": "all" },
    { "kind": "leaper", "offsets": [[1, 1]], "symmetry": "all" }
  ]
}
```

| key | meaning |
|---|---|
| `id` | unique piece id (`king queen rook bishop knight pawn` are the standard ones) |
| `name` | display name |
| `symbol` | one uppercase letter for notation and board layouts |
| `art` | SVG file in the mod folder (`viewBox="0 0 100 100"`); optional |
| `svg` | filled in by the loader from `art`; do not write it yourself |
| `looksLike` | draw this piece with another piece's art, e.g. `"pawn"` |
| `value` | material value in centipawns, used by the internal engine |
| `royal` | losing it loses the game (kings) |
| `role` | evaluation hint: `pawn`, `knight`, `bishop`, `rook`, `queen`, `king`, `other` |
| `moves` | list of movement patterns (below) |
| `onCapture` | capture effect (below); default `normalCapture` |
| `promotes` | promotes on the board's promotion rank |
| `castles` / `castlePartner` | royal piece that castles / the rook-like partner |
| `resetsFifty` | moving it resets the 50-move counter (pawns) |
| `minor` | a lone minor piece cannot mate (insufficient material) |
| `description` | one line shown in the piece list |

Art: use `fill="currentColor"` for the body (the app tints it with the team colour)
and `stroke="var(--pc-outline,#15151a)"` for outlines.

### Movement patterns

Offsets are in the **team frame**: `[x, y]` where **+y is forward for the team
that owns the piece** and +x is its right hand. A pawn written as `[0, 1]` walks
toward the enemy on every side of every board.

| key | meaning |
|---|---|
| `kind` | `"rider"` slides until blocked (rook, bishop, queen) · `"leaper"` jumps to the offset (knight, king) |
| `offsets` | list of `[dx, dy]` |
| `symmetry` | `"none"` (as written) · `"mirror"` (adds the left/right mirror) · `"all"` (all 8 rotations and reflections) |
| `mode` | `"both"` (move or capture, default) · `"move"` (move only) · `"capture"` (must capture) |
| `minSteps` / `maxSteps` | riders only (pawn double step = rider with `minSteps: 2, maxSteps: 2`) |
| `jumps` | leapers: `true` (default) ignores pieces in between; `false` needs a clear straight or diagonal path |
| `firstMoveOnly` | only before the piece's first move |
| `fromRank` | only from this team-frame rank (0 = own back rank) |
| `doubleStep` | a move of 2+ steps leaves an en-passant target behind |
| `enPassant` | this capture pattern may capture en passant |

The standard pawn, for reference:

```json
"moves": [
  { "kind": "leaper", "offsets": [[0, 1]], "mode": "move", "jumps": false },
  { "kind": "rider", "offsets": [[0, 1]], "mode": "move", "minSteps": 2, "maxSteps": 2, "firstMoveOnly": true, "doubleStep": true },
  { "kind": "leaper", "offsets": [[1, 1]], "symmetry": "mirror", "mode": "capture", "enPassant": true }
]
```

### Capture effects (`onCapture`)

| value | what happens |
|---|---|
| `normalCapture` | default |
| `cloneToMyTeam` | normal capture, then a copy of the captured piece joins the capturer's team on the first empty square next to it |
| `convert` | the capturer stays put; the target switches sides |
| `explode` | target, capturer and every non-royal piece next to the target vanish |
| `freeze` | normal capture; enemy pieces next to the landing square skip their next turn |

Royal pieces are never cloned, converted or blown up. The internal engine uses the
same rules code as the game, so search and real play never disagree.

## 3. Boards and variant rules

```json
{
  "id": "wizard-arena",
  "name": "Wizard Arena 10x8",
  "description": "Shown in the board picker.",
  "width": 10,
  "height": 8,
  "teams": [
    { "name": "White", "color": "#f4f1e8", "forward": "north" },
    { "name": "Black", "color": "#23232b", "forward": "south" }
  ],
  "layout": [
    "R1 N1 B1 W1 Q1 K1 W1 B1 N1 R1",
    "P1 P1 P1 P1 P1 P1 P1 P1 P1 P1",
    ". . . . . . . . . .",
    ". . . . # # . . . .",
    ". . . . # # . . . .",
    ". . . . . . . . . .",
    "P0 P0 P0 P0 P0 P0 P0 P0 P0 P0",
    "R0 N0 B0 W0 Q0 K0 W0 B0 N0 R0"
  ],
  "royalRule": "checkmate",
  "promotionTo": ["queen", "wizard", "rook", "knight"]
}
```

| key | meaning |
|---|---|
| `id`, `name`, `description` | identity and the text in the board picker |
| `width`, `height` | size (at most 256 squares, 26 files) |
| `teams` | 2 to 8 teams: `name`, `color` (hex), `forward` (`north`, `south`, `east`, `west`; default `north`); on hex boards `turn` instead (0–5 steps of 60°, each team's frame is rotated that many times) |
| `layout` | rows from the TOP row down; tokens `.` empty, `#` hole (no square), `<SYMBOL><team>` a piece (team index from 0) |
| `legend` | `{"W": "wizard"}` when two pieces share a symbol |
| `royalRule` | `"checkmate"` (classic, 2 teams) or `"capture"` (royals can be taken; that team is out; last team standing wins; needed for 3+ teams) |
| `promotionRank` | team-frame rank where promoting pieces promote (default: far edge) |
| `promotionTo` | piece ids a pawn may promote to |
| `fiftyMoveRule`, `repetitionDraw` | draw rules (true by default) |
| `pieceValues` | per-board value overrides for the internal engine, `{"wizard": 500}` |
| `goalSquares` | King of the Hill: a royal on any of these squares wins, e.g. `["d4","e4","d5","e5"]` |
| `checksToWin` | Three-check: number of checks that wins |
| `atomic` | captures explode the capturer and every adjacent non-pawn (royals too); royals cannot capture |
| `castling` | `"classic"` or `"fixed"` (Chess960: king and rook end on the c/d or g/f files) |
| `randomBackRank` | shuffle the back rank every game (one of the 960 setups) |
| `antichess` | losing chess: captures are compulsory, no check, a team wins by losing all its pieces or having no move |
| `noChecks` | Racing Kings: no move may give check |
| `goalRace` | Racing Kings tie rule: if White's king reaches the goal first, Black gets one more move to draw |
| `fog` | fog of war: each side sees only its own pieces and the squares they reach (use with `royalRule: "capture"`) |
| `duck` | Duck Chess: after each move the mover places a neutral duck on another empty square; nothing passes through or lands on it; capture the king to win; a side with no move wins. Humans only: engine seats are refused (use with `royalRule: "capture"`) |
| `bughouse` | Bughouse: a drop board (`drops: true`) whose captures go to the partner on the linked board instead of the capturer. Played only as a 4-player LAN match (two boards, teams of two). Humans only |
| `hex` | hexagonal board in axial coordinates: cell (x, y) is column q = x, row r = y; use `active` to cut the hexagon out of the grid. Six neighbours per cell; forward for `turn` 0 is +r. Pieces must use `symmetry: "none"` (the eight square symmetries make no sense on hexes) |
| `cards` | Card Chess: each turn the side to move holds a card drawn from the position (Calm, Double move, Freeze, Pawn rush, King sprint). Internal engine only; not with `drops`, `duck` or `fog` |
| `drops` | Crazyhouse: captured pieces join the capturer's hand and can be dropped |

A team may have at most one royal piece; a team with none (Horde) loses when all
its pieces are gone. Anything that is not plain 8x8 standard chess is a **variant**:
external UCI engines are disabled there and the internal engine plays it.
Complete examples: `mods/variants/boards/*.json` and `mods/four-player/`.

### Special rules (`rules`): the visual rule editor

A board may carry up to 16 `"when X, then Y"` rules (**Mods → Board editor → Special
rules** builds them with no code). They are plain data from a fixed catalog that the core
runs after every move, in order; nothing in a mod can run code. Boards with rules need 2
teams and are never played by external UCI engines; the internal engine follows them.

```json
"rules": [
  { "when": { "type": "reach", "squares": ["d5", "e5"] }, "then": { "type": "win" }, "piece": "pawn" },
  { "when": { "type": "capture" }, "then": { "type": "changeSide" } },
  { "when": { "type": "always" }, "then": { "type": "forbid", "squares": ["e4"] }, "team": 1 }
]
```

| `when.type` | Fields | Fires when |
|---|---|---|
| `always` | | standing rule (only with `forbid` / `fog`) |
| `moves` | | after any move |
| `reach` | `squares` | the moving piece lands on one of `squares` |
| `reachRank` | `rank` | it lands on that rank counted from its own side (1 = home rank) |
| `capture` | | the moving piece captures |
| `captured` | | a piece is captured (`piece` filters the captured kind) |
| `checks` | `n` | the mover has given `n` checks in the game |
| `turn` | `n` | move `n` is completed by both teams (`team` = who the effect is for) |
| `occupy` | `squares`, `count` | the mover has at least `count` pieces on `squares` |
| `piecesLeft` | `n` | the opponent has `n` pieces or fewer |
| `promote` | | the move promotes |
| `castle` | | the move castles |

| `then.type` | Fields | Effect (the "mover" is the team that just moved) |
|---|---|---|
| `win` / `lose` / `draw` | | ends the game ("special rule") |
| `changeSide` | | capture: the captured piece joins the mover on the capturer's start square; otherwise the moving piece joins the opponent |
| `cloneCaptured` | | a copy of the captured piece joins the mover next to it (capture conditions only) |
| `extraMove` | | the mover moves again (never twice in a row) |
| `transform` | `into` | the moving piece becomes `into` (not a royal piece) |
| `explode` | | the capturer and all non-royal neighbours vanish (capture conditions only) |
| `freeze` | | enemy pieces next to the moving piece skip their next move |
| `remove` | | the moving piece vanishes |
| `spawn` | `piece`, `square` | a mover's piece appears on `square` if it is empty |
| `teleport` | `square` | portal: the moving piece jumps on to `square` if it is empty (use with a `reach` condition) |
| `slide` | | ice: the moving piece keeps sliding in the direction it moved while it stands on the condition's squares and the next cell is empty (needs a `reach` condition) |
| `forbid` | `squares` | standing: nobody (or `team`) may move onto those squares |
| `fog` | `squares` | standing: those squares are hidden from the players (or from `team`); the engine still sees them |

Filters on any rule: `piece` (piece id; the moving piece, or the captured one for
`captured`) and `team` (0 = first team; only when that team moved). Royal pieces never
change side, transform or vanish through a rule.

## 4. Engines

### 4.1 Engine presets (no code)

An engine preset is a JSON file listed under `engines` in `mod.json`. You can also
make one in the app: **Engines → Clone** on any engine, change it, **Save engine**.

```json
{
  "id": "merlin",
  "name": "Merlin",
  "tier": "club",
  "description": "Aggressive club player that loves the initiative.",
  "backend": { "type": "internal" },
  "style": "aggressive",
  "elo": 1800,
  "moveTimeMs": 800,
  "useBook": true
}
```

| key | meaning |
|---|---|
| `id`, `name` | identity (the app shows `<mod-id>:<id>`) |
| `backend` | `{ "type": "internal" }` or `{ "type": "uci", "path": "C:/engines/engine.exe" }` |
| `style` | `default`, `aggressive`, `defensive`, `human`, `unpredictable`, `endgame`, `magnus`, `fischer`, `kasparov`, `capablanca`, `romantic`, `positional` (named ones are heuristic presets *inspired by* a playing style, not models of real players) |
| `chaos` | 0..1, only for `unpredictable` (1 = almost random) |
| `elo` | strength limit (400..3000); leave out or `null` for full strength |
| `depth`, `nodes` | optional hard limits on the search |
| `moveTimeMs` | thinking time per move in milliseconds |
| `useBook` | play opening-book moves while the game follows a book line (section 8) |
| `resign`, `resignBelowCp` | only for `endgame` style (a joke/trainer mode that throws games) |
| `persona` | id of a roundtable personality: the engine talks during the game (section 7) |
| `tier` | strength-ladder group in the seat picker: `random`, `stupid`, `beginner`, `casual`, `club`, `strong`, `max` |
| `description` | one line shown under the name |
| `adaptive` | `true` = its ELO follows the game (eases off when winning easily, tries harder when losing); starts at `elo` (1200 if unset) |
| `net` | `true` = the internal engine blends the Forge Net trained on this computer into its evaluation (plain 8x8 chess only; ignored if no network is trained) |
| `humanClock` | `true` = under clock pressure the engine plays shallower and slips more, like a person (internal engine) |
| `styleShift` | `true` = the engine attacks when it is worse and plays safe when clearly better (internal engine) |
| `ponder` | `true` = the engine keeps thinking on your time (UCI engines that support pondering) |
| `params` | evaluation weights that replace the style's (set by the app for "your double"; mods normally leave it out) |
| `imitate` | `true` = "your double": plays the moves you chose in positions from your own games (set by the app) |

How `elo` limits the internal engine (approximate, calibrated by feel and self-play,
not against rated players):

| quantity | formula (e = elo clamped to 400..3000) |
|---|---|
| max depth | 1 + (e − 400) / 250 |
| max nodes | 300 × 2^((e − 400) / 180) |
| evaluation noise | (2200 − e) / 8 centipawns, at least 0 |
| blunder rate | (1800 − e) / 4000, at least 0 (a "natural" mistake: grabbing material, a plausible but worse move) |
| choice temperature | (2400 − e) / 6, at least 10 |

The bundled `engine-ladder` mod has twelve examples from `dice` (almost random) to
`max` (full strength): copy one to start.

### 4.2 External UCI engines

Any program that speaks the UCI protocol works (Stockfish, Lc0, your own). In the
app: **Engines → Add engine → External UCI**, pick the `.exe` with the folder
button (or paste its path), press **Test**, then **Save engine**.

What ChessForge sends: `uci`, `isready`, `setoption name UCI_LimitStrength value true`
and `setoption name UCI_Elo value N` when the engine supports them (otherwise
`Skill Level`), `position startpos moves ...` or `position fen ...`,
`setoption name MultiPV value N` when it needs several ranked moves, and
`go movetime N` (plus `depth`/`nodes` when set). It reads `info ... multipv ... score
cp|mate ... pv ...` and `bestmove`.

External engines only play standard chess (8x8, standard pieces and rules). GPL
engines (Stockfish, Lc0, Maia) must not be bundled inside a closed app: users install
them and point ChessForge at the program; ChessForge stores only the path.

A minimal UCI engine (Python, plays a random legal move) to show the protocol;
`python-chess` (GPL-3.0) is used only to list legal moves:

```python
import random, sys
import chess  # pip install python-chess

board = chess.Board()
for line in sys.stdin:
    cmd = line.strip().split()
    if not cmd:
        continue
    if cmd[0] == "uci":
        print("id name RandomMover\nid author me\nuciok", flush=True)
    elif cmd[0] == "isready":
        print("readyok", flush=True)
    elif cmd[0] == "position":
        board = chess.Board() if cmd[1] == "startpos" else chess.Board(" ".join(cmd[2:8]))
        if "moves" in cmd:
            for m in cmd[cmd.index("moves") + 1:]:
                board.push_uci(m)
    elif cmd[0] == "go":
        move = random.choice(list(board.legal_moves))
        print(f"info depth 1 score cp 0 pv {move.uci()}\nbestmove {move.uci()}", flush=True)
    elif cmd[0] == "quit":
        break
```

On Windows, wrap it as an `.exe` (for example with PyInstaller) or point ChessForge at
a `.bat` that runs it.

### 4.3 A brand-new engine inside the program (Rust)

Only needed for something presets cannot express. The engine code lives in
`src-tauri/src/engines/`:

- `internal/` is the built-in search (alpha-beta with the rules from `core/rules.rs`,
  works on every variant). `EvalParams` in `internal/` holds the evaluation weights;
  `styles/mod.rs` maps each `style` to weights (`eval_params`) and to how a move is
  picked from the ranked list (`choose`).
- To add a backend, add a variant to `Backend` in `engines/mod.rs` and handle it in
  `EngineHost::think`, returning a ranked list of legal moves. Everything else (book,
  style, strength, tournaments, multi-board) then works unchanged.
- Rules, results, clocks and legality always stay in the Rust core; the interface
  only draws and sends intents. Run `cargo test` in `src-tauri` after a change.

## 5. Themes

```json
{
  "id": "purple-board",
  "name": "Purple board",
  "layer": "board",
  "vars": { "--sq-light": "#efe6ff", "--sq-dark": "#7b5cff", "--sq-border": "#2a1a4a", "--coord": "#2a1a4a" }
}
```

| key | meaning |
|---|---|
| `id`, `name` | identity |
| `layer` | `background`, `buttons` or `board` (the user mixes one of each) |
| `vars` | CSS custom properties only (no `url()`) |
| `source` | filled in by the loader |
| `reward` | campaign level id; the theme stays hidden until that level is won (see `mods/campaign`) |

Useful variables:

- background: `--bg --panel-bg --surface-2 --panel-border --panel-blur --panel-shadow --text --text-dim --text-inverse --accent --accent-2 --field-bg --field-border --font --font-display --radius --scrim`
- buttons: `--btn-bg --btn-text --btn-border --btn-radius --btn-shadow --btn-hover-bg --btn-primary-bg --btn-primary-text --btn-transform`
- board: `--sq-light --sq-dark --sq-border --coord --sq-line --hl-last --hl-sel --hl-check --hl-hover --target --mark-best --mark-worst --mark-pv --mark-trail --pc-accent --pc-gold`

Keep text at WCAG-AA contrast (4.5:1) against `--panel-bg` and `--bg`. The full token
list is in `docs/DESIGN_TOKENS.md`.

## 6. Piece-art sets

A piece set only changes how pieces look, never the rules.

```json
{
  "id": "kawaii",
  "name": "Kawaii",
  "description": "Pastel chibi pieces",
  "art": {
    "king": "art/kawaii-king.svg",
    "queen": "art/kawaii-queen.svg",
    "pawn": "art/kawaii-pawn.svg"
  }
}
```

- Keys of `art` are piece ids (`king queen rook bishop knight pawn`, or a mod piece
  id). Pieces you leave out use the default art.
- Each SVG uses `viewBox="0 0 100 100"`. The team colour arrives as `currentColor`;
  `var(--pc-outline,#15151a)` is the contrasting ink; `var(--pc-accent)` and
  `var(--pc-gold)` are theme accents. Keep one team-coloured area so both sides stay
  distinguishable, and keep the silhouette readable at about 48 px.
- The set appears in **Themes → Piece set** with id `<mod-id>:<set-id>`.

## 7. Roundtable personalities (phrase banks)

Personalities talk in the **Roundtable** (several engine voices discuss a position)
and during games when banter is on. Their lines are templates filled with real
engine data, so they never invent moves.

```json
{
  "id": "merlin",
  "name": { "en": "Merlin", "es": "Merlín" },
  "style": "aggressive",
  "elo": 1900,
  "avatar": "avatars/merlin.svg",
  "phrases": {
    "en": {
      "open": ["{san}! The initiative is ours, {eval}."],
      "agree": ["{other} is right: {san}."],
      "disagree": ["{otherSan}? Too slow, {other}. {san} ({eval})."],
      "retort": ["{otherSan} is only {otherEval}, {other}. {san} gives {eval}."],
      "mate": ["{san}, and mate is coming."],
      "winning": ["{eval}. This is over."],
      "losing": ["{eval}... I overdid it."],
      "move": ["{san}! Keep pushing."],
      "expected": ["{san}, as planned, {other}."],
      "surprised": ["{san}? Bold, {other}."]
    },
    "es": { "open": ["¡{san}! La iniciativa es nuestra, {eval}."] }
  }
}
```

| key | meaning |
|---|---|
| `id` | unique personality id |
| `name` | display name per language; `en` is required |
| `style` | the engine style it thinks with (section 4.1) |
| `elo` | strength when it plays as a rival bot |
| `avatar` | SVG file in the mod folder |
| `phrases` | language → kind → list of templates (one is picked at random) |

Kinds: `open` (first opinion), `agree`, `disagree`, `retort` (answer to another
voice), `mate`, `winning`, `losing`, `move` (banter after its own move), `expected`
and `surprised` (reaction to the opponent's move). Placeholders: `{san}` the move,
`{eval}` the evaluation, `{other}` the other voice's name, `{otherSan}` and
`{otherEval}` that voice's move and evaluation, `{reply}` the expected reply. A
missing language falls back to English. To make an engine preset talk in games,
set its `persona` to this id.

## 8. Opening-book lines

The default opening book has 20 named main lines (copied verbatim from the
lichess `chess-openings` data, CC0). Edit it in **Database → Opening book**: remove
lines or add your own with an ECO code, a name and the moves.

| key | meaning |
|---|---|
| `eco` | ECO code such as `C42` (up to 8 characters; may be empty) |
| `name` | line name |
| `moves` | SAN from the start position with English letters (`N B R Q K`), e.g. `1. e4 e5 2. Nf3 Nf6` |

Every line is replayed when saved; an illegal move is refused with its move number.
Engines with `useBook` play a book move while the current position appears in any
line (transpositions count); after that they think for themselves. Moves learned
from your own games form a second, personal book that is used after the named lines.

## 9. Tournaments, many boards and God Mode (how they use your engines)

- **Tournaments** take any engines (presets, your saved engines, UCI engines on
  standard boards). Formats: round robin, gauntlet, Swiss, knockout. With **Play
  several games at the same time** on, up to N games run at once, each with its own
  engine instances; N is capped at the computer's CPU threads. Every game is saved as
  PGN in the tournament folder.
- **All boards** (the grid button at the top) shows every open game as a tile. Engine
  games keep playing while minimised; your games wait for you. Running tournament
  games appear there too.
- **God Mode** (needs the admin code from Settings → About): pause the engines, force
  the next move for either side, or lock manual intervention, in your games and in
  running tournaments.

## 10. Recipes: how to do X

**A piece that moves like a knight or a bishop (Archbishop).**
`"moves": [{ "kind": "leaper", "offsets": [[1, 2]], "symmetry": "all" }, { "kind": "rider", "offsets": [[1, 1]], "symmetry": "all" }]`, `"value": 850`.

**A piece that only captures diagonally backwards.**
`{ "kind": "leaper", "offsets": [[1, -1]], "symmetry": "mirror", "mode": "capture" }`.

**A 10x10 board with holes in the middle.** Set `width`/`height` to 10, write ten
rows of ten tokens, put `#` where there is no square.

**A four-player free-for-all.** Four `teams` with `forward` `north`, `east`, `south`,
`west`, `"royalRule": "capture"`; see `mods/four-player/`.

**King of the Hill on your own board.** Add `"goalSquares": ["d4","e4","d5","e5"]`.

**A beginner bot that blunders naturally.** Engine preset with `"style": "human"`,
`"elo": 800`, `"tier": "beginner"`.

**A bot that plays almost at random.** `"style": "unpredictable"`, `"chaos": 1`,
`"depth": 1`, `"tier": "random"`.

**A talking rival.** Make a personality (section 7) and an engine preset with
`"persona": "<its id>"`.

**Your own engine in a tournament with 4 games at once.** Add it under Engines
(UCI or a cloned preset), open **Tournaments**, tick it and the opponents, switch on
**Play several games at the same time**, set **Games at once** to 4, Start.

**A theme that unlocks with the campaign.** Add `"reward": "<level id>"` to a theme
(see `mods/campaign/` for the level ids).

**Share a mod.** **Mods → Installed → Export .zip**; the other person uses **Import
.zip**. Imports are checked first (at most 500 files / 20 MB, paths inside one mod
folder, the mod must load without errors) or nothing is installed.

**Make a mod without writing JSON.** **Mods → Piece editor** and **Board editor**
draw moves and boards, validate live and **Save as mod** writes a normal data mod.

## 11. Checklist before you share

1. `mod.json` lists every file; ids are unique and lowercase.
2. **Mods → Reload mods** shows no errors for your mod.
3. New pieces appear in a board's `layout` or `promotionTo`.
4. Start a game on your board against the internal engine and play a few moves.
5. Art is original or has a license that allows sharing (CC0 is simplest); say so in
   the mod `description` or a `LICENSE` file in the mod folder.
