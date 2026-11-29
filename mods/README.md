# ChessForge mods

A mod is a folder with a `mod.json`. It can add **pieces**, **boards**, **engine
presets**, **themes** and **piece-art sets** — all as JSON (+ SVG art). No code, no rebuild.

Where mods are loaded from (in this order):
1. `mods/` shipped with the app (this folder: `alien-ufo`, `four-player`).
2. Your user mods folder: `%APPDATA%\dev.chessforge.app\mods\` on Windows (the
   exact path is shown in the app under **Mods**).

After adding or editing files press **Mods → Reload mods**. Broken files are
listed with their error and skipped; they never crash the app.

```
my-mod/
  mod.json
  pieces/wizard.json
  art/wizard.svg
  boards/wizard-arena.json
  engines/merlin.json
  themes/purple-board.json
  piecesets/kawaii.json
```

```json
{
  "id": "my-mod",
  "name": "My mod",
  "version": "1.0.0",
  "author": "me",
  "description": "What it adds",
  "pieces":  ["pieces/wizard.json"],
  "boards":  ["boards/wizard-arena.json"],
  "engines": ["engines/merlin.json"],
  "themes":  ["themes/purple-board.json"],
  "pieceSets": ["piecesets/kawaii.json"]
}
```

Ids must be unique across all loaded mods. Paths must stay inside the mod folder.

---

## (a) Add a new piece

1. Create `pieces/<id>.json`:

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

2. Draw `art/<id>.svg` with `viewBox="0 0 100 100"`. Use `fill="currentColor"` for
   the body (the app tints it with the team colour) and
   `stroke="var(--pc-outline,#15151a)"` for outlines. Scripts, event handlers and
   external links are stripped on load.
3. List it in `mod.json` → `pieces`, and put it on a board (step b) or in a
   board's `promotionTo`.

### Movement patterns

Offsets are in the **team frame**: `[x, y]` where **+y is forward for the team
that owns the piece** and +x is its right hand. A pawn written as `[0, 1]` walks
toward the enemy on every side of every board.

| field | meaning |
|---|---|
| `kind` | `"rider"` slides until blocked (rook/bishop/queen) · `"leaper"` jumps to the offset (knight/king) |
| `offsets` | list of `[dx, dy]` |
| `symmetry` | `"none"` (as written) · `"mirror"` (+ left/right mirror) · `"all"` (all 8 rotations/reflections) |
| `mode` | `"both"` (canMove + canCapture, default) · `"move"` (move only) · `"capture"` (mustCapture) |
| `minSteps` / `maxSteps` | riders only (e.g. pawn double step = rider `minSteps:2, maxSteps:2`) |
| `jumps` | leapers: `true` (default) ignores pieces in between; `false` needs a clear straight/diagonal path |
| `firstMoveOnly` | only before the piece's first move |
| `fromRank` | only from this team-frame rank (0 = own back rank) |
| `doubleStep` | a 2+ step move leaves an en-passant target |
| `enPassant` | this capture pattern may capture en passant |

### Piece flags

`royal` (losing it loses the game), `promotes` (promotes on the board's
promotion rank), `castles` / `castlePartner` (king/rook castling), `resetsFifty`
(pawn-like 50-move reset), `minor` (lone minor can't mate), `role` (eval hint:
`pawn|knight|bishop|rook|queen|king|other`), `value` (centipawns for the
internal engine; boards can override with `pieceValues`).

### Capture effects (`onCapture`)

| effect | what happens |
|---|---|
| `normalCapture` | default |
| `cloneToMyTeam` | normal capture, then a copy of the captured piece joins the capturer's team on the first empty square next to it (UFO) |
| `convert` | the capturer stays put; the target switches sides |
| `explode` | target, capturer and every non-royal piece next to the target vanish |
| `freeze` | normal capture; enemy pieces next to the landing square skip their next turn |

Royal pieces are never cloned, converted or blown up. The internal engine uses
exactly the same rules code, so search and real play never disagree.

## (b) Add a new board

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

- `layout` rows go from the TOP row down. Tokens: `.` empty, `#` hole (no square),
  `<SYMBOL><team>` a piece (team index starts at 0). Use `"legend": {"W": "wizard"}`
  if two pieces share a symbol.
- `forward`: `north | south | east | west` (4-player boards use all four).
- `royalRule`: `"checkmate"` (classic; 2 teams) or `"capture"` (kings can be
  taken, that team is eliminated, last team standing wins; required for 3+ teams).
- Optional: `promotionRank` (team-frame rank, default far edge), `fiftyMoveRule`,
  `repetitionDraw`, `pieceValues`.
- Each team needs exactly one royal piece. Max 256 squares, 26 files, 8 teams.
- Anything that is not plain 8x8 standard chess is a **variant**: external UCI
  engines are disabled there and only the internal engine plays.

## (c) Add a new engine

Engines are presets (configs), not code:

```json
{
  "id": "merlin",
  "name": "Merlin (aggressive 1800)",
  "backend": { "type": "internal" },
  "style": "aggressive",
  "elo": 1800,
  "moveTimeMs": 800
}
```

For an external engine use `"backend": { "type": "uci", "path": "C:/engines/stockfish.exe" }`
— or simply add it in the app under **Engines → Add engine** (Browse + Test).
Styles: `default, aggressive, defensive, human, unpredictable (+ "chaos": 0..1),
endgame (throws on purpose; "resign": true), magnus, fischer, kasparov, capablanca`
(the named ones are *inspired-by heuristic presets*, not models of real players).
Other fields: `depth`, `nodes`, `useBook`, `resignBelowCp`.

GPL engines (Stockfish, Lc0, Maia) must not be bundled inside a closed app:
users install them and point ChessForge at the binary.

To write a brand-new engine in Rust instead, add a backend next to
`src-tauri/src/engines/internal` and wire it in `EngineHost::think`.

## (d) Add a new theme

```json
{
  "id": "purple-board",
  "name": "Purple board",
  "layer": "board",
  "vars": { "--sq-light": "#efe6ff", "--sq-dark": "#7b5cff", "--sq-border": "#2a1a4a", "--coord": "#2a1a4a" }
}
```

`layer` is `background`, `buttons` or `board`; the user mixes one of each.
Only CSS custom properties are accepted (no `url()`). Useful variables:

- background: `--bg --panel-bg --surface-2 --panel-border --panel-blur --panel-shadow --text --text-dim --text-inverse --accent --accent-2 --field-bg --field-border --font --font-display --radius --scrim`
- buttons: `--btn-bg --btn-text --btn-border --btn-radius --btn-shadow --btn-hover-bg --btn-primary-bg --btn-primary-text --btn-transform`
- board: `--sq-light --sq-dark --sq-border --coord --sq-line --hl-last --hl-sel --hl-check --hl-hover --target --mark-best --mark-worst --mark-pv --mark-trail --pc-accent --pc-gold`

Full token list and contrast rules: `docs/DESIGN_TOKENS.md`. Keep text at WCAG-AA
contrast (4.5:1) against `--panel-bg` and `--bg`.

## (e) Add a piece-art set

A piece set only changes how pieces LOOK; it never changes rules. Colored and
illustrated sets (kawaii, samurai armor, steampunk…) go here.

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

- Keys are piece ids (`king queen rook bishop knight pawn`, or any mod piece id
  such as `alien`). Pieces you leave out use the default **Minimal** art (or the
  piece's own art for mod pieces).
- Each SVG uses `viewBox="0 0 100 100"`. Team colour arrives as `currentColor`;
  `var(--pc-outline,#15151a)` is the contrasting ink for that team;
  `var(--pc-accent)` and `var(--pc-gold)` are theme accents. Fixed colours (pastel
  fills, red lacquer, copper) are allowed — keep one team-coloured area so both
  sides stay distinguishable, and keep the silhouette readable at ~48 px.
- The set appears in **Themes → Piece set** as `<name> · mod`, with id
  `<mod-id>:<set-id>`. Scripts, event handlers and external links are stripped.

Working examples: `alien-ufo/piecesets/saucer.json` (replaces only the pawn) and
the illustrated sets `set-kawaii/`, `set-samurai/`, `set-steampunk/` (all six pieces).

## (f) Variant rules (board fields)

Boards can switch on small rule hooks — see `variants/` for complete examples:

| field | effect |
|---|---|
| `goalSquares: ["d4","e4"]` | King of the Hill: a royal on any of these squares wins |
| `checksToWin: 3` | Three-check |
| `atomic: true` | captures explode (capturer + adjacent non-pawns, royals too); royals cannot capture |
| `castling: "fixed"` | Chess960-style castling (king to the c/g file, rook next to it) |
| `randomBackRank: true` | shuffle the back rank every game (one of 960 setups) |
| `drops: true` | Crazyhouse: captured pieces go to the hand and can be dropped |

These need 2 teams and `royalRule: "checkmate"`; external UCI engines are disabled on them.

## (g) Make mods without writing JSON, and share them

**Mods → Piece editor** draws a piece's moves on a grid (leap / slide, move-only /
capture-only) and shows what the core computes. **Mods → Board editor** paints
squares, holes, teams and the starting pieces. Both validate live and **Save as mod**
writes a normal data mod into your user mods folder. You can still paste and edit
the generated JSON by hand — it round-trips.

**Mods → Installed → Export .zip** packs any mod into one file; **Import .zip** installs
one. Imports are checked first: at most 500 files / 20 MB, every path must stay
inside one mod folder, and the mod must load without errors — otherwise nothing is
installed.

## Licenses of the example mods

All art in `alien-ufo/` and in the app itself (including the six built-in piece
sets) is original work made for ChessForge (no third-party assets). Fonts and
icons are listed in `CREDITS.md`.
