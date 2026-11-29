# Phase 7 report — accessibility and safety net

Status: **done and verified** (Rust 63 tests passed / 2 ignored, incl. the backup round-trip; UI 10 tests; `npm run build` clean; live click-through over CDP with no console errors).

## What landed

| feature | where |
|---|---|
| Keyboard play | `ui/Board.tsx`: the board is focusable; arrow keys move a cursor square, Enter/Space picks a piece and places it on a legal target, Escape cancels. Legality still comes from the core (`legal` list); the UI only moves a cursor |
| Screen reader | `ui/Board.tsx` live region describes the cursor square (“Caballo (Blancas) en b1”, “c3: vacía · destino legal”); `ui/App.tsx` announces every move played (“Negras jugaron c5”). All strings are in `ui/locales` (`board.kb*`) |
| Colour-blind mode | Settings → Board → “Modo para daltónicos”. Arrows then differ by **shape**, not just colour: best = solid with a plain head, worst = dashed with a square head, prediction = dotted with a round head, and every arrow gets a contrasting halo |
| Backup / restore | `src-tauri/src/backup.rs`: one `.zip` with `chessforge-backup.json`, `chessforge.db` (SQLite online backup API) and your user `mods/`. Restore checks the archive first (manifest, database present and readable, safe paths, 512 MB limit) and only then swaps the data in. Commands `backup_create` / `backup_restore`; buttons in Settings → Data |
| Welcome screen | `ui/welcome.tsx` + `app.rs::welcome_info`: Quick play (you vs the internal engine with your time control), Continue (last unfinished game), and your stats (games as Human, score, puzzles solved, top-rated engine). Can be turned off in the screen itself or in Settings |
| Continue last game | `app.rs::persist_last` stores the game in progress after each move (settings key `lastGame`); `continue_last` rebuilds it by replaying the moves through the core (Chess960 layouts and FEN starts included) |

## Definition of done — verified

- **Keyboard**: live — focusing the board announced “Caballo (Blancas) en b1”; Enter selected it (“… seleccionado, 2 jugadas”); ArrowUp ×2 + ArrowRight reached “c3: vacía · destino legal”; Enter played **Nc3**, and after the reply the live region read “Negras jugaron c5”. Screenshot: `docs/screenshots/p7-keyboard.png`.
- **Colour-blind**: live — with the mode on, the analysis arrows rendered as `solid → plain head`, `dash 16 12 → square head`, `dot 2 14 → round head`, all with halos. Screenshot: `p7-colorblind.png`.
- **Backup / restore**: Rust test `backup_wipe_restore_brings_everything_back` (record a game + a setting + a user mod → back up → wipe all → restore → games, book, ratings, setting and mod are back; a zip that is not a backup is rejected and nothing is touched). Live: 16 stored games → backup (17 KB) → a new game makes 17 → restore → 16 again, and the user mod `camel-chess-mod` is still installed.
- **Welcome / Continue**: live — after a reload the screen showed “Bienvenido de nuevo”, Continue “Ajedrez estándar · 3 medias jugadas”, 8 games as Human, 38 %, 1/2 puzzles, top engine 1500. Pressing Continue loaded `e4 c5 Nf3` and closed the screen. Screenshot: `p7-welcome.png`.

## Licenses / data added

None. No new libraries or data files.

## Honest limits / open decisions

1. The **screen-reader text was checked through the page's live-region text**, not with a real screen reader (NVDA/Narrator). The wording is there and updates; how each reader paces it was not tested.
2. The **backup and restore buttons use the native file dialogs**; the live test called the same commands with a path (the dialogs were not clicked through). The full wipe-then-restore was proven in the Rust test; live, restore was proven by undoing a change.
3. **Restore replaces everything** (games, book, stats, ratings, puzzles, settings, user mods) — it does not merge. The UI asks for confirmation first.
4. **Continue does not restore clocks**: the game resumes untimed. Engine seats, board and moves are restored.
5. The backup holds your **user** mods only; built-in mods come with the app. External engine binaries are not included (only their paths, inside the database).
