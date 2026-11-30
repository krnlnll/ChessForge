PROJECT ROOT FILE: CLAUDE.md

# CLAUDE.md — ChessForge (working name; rename freely)

## What this is
A LOCAL desktop chess program: a board where multiple chess engines play, teach,
and compete, with full support for CUSTOM pieces, CUSTOM boards, engine
personalities, analysis overlays, themes, and a mod system. Single-player dev,
no budget: every dependency, engine and service MUST be free/open-source.

## Stack (all free)
- Runtime/UI: Tauri 2 (Rust core + web front end). Small signed binaries, low RAM,
  cross-platform. If Tauri setup blocks you after 2 honest attempts, fall back to
  Electron + TypeScript and record why in the report.
- Front end: TypeScript + React + Vite. Board/animation via HTML canvas or SVG.
- Core rules + internal engine: Rust (in the Tauri backend), exposed to the UI
  through Tauri commands. All chess logic is server-side (Rust), never trusted to
  the UI.
- External engines: launched as child processes over the UCI protocol.
- Storage: SQLite (bundled, free) in the app data folder.

## Hard rules
- FREE ONLY. No paid libs, no paid APIs, no paid engines bundled.
- Rules logic lives in Rust. The UI only renders and sends intents. Never let the
  UI decide legality, captures, or results.
- No `while` busy-loops where events/async suffice. No deprecated APIs.
- No placeholders, no TODO stubs in "done" code. If a thing can't be finished,
  stop and report it (see Stop conditions in the task prompt).
- Original art only. Do NOT copy chess.com / lichess assets, logos or piece sets.
  Generate original SVG/art or use CC0 assets with the license noted.

## Commands
- `npm install` then `npm run tauri dev` to run.
- `npm run tauri build` to produce binaries.
- Rust tests: `cargo test` and `cargo test -p chessforge-core` (both from
  `src-tauri`). TS tests: `npm test`.
- `core/` is the shared crate (rules, engines, review, default book). ChessForge
  Lite (krnlnll/ChessForgeAPP) links it as a git submodule: keep it free of
  Tauri, SQLite and desktop-only code.
- After ANY change: build must pass and the relevant test suite must pass.

## Definition of done (global)
Build passes, tests pass, no console/Rust errors at runtime, and the feature is
verified by actually launching the app and exercising it.

## Forbidden / ask-first
- Bundling GPL engine binaries into the sellable app (GPL conflict). Default:
  engines are installed/downloaded separately by the user; store only the path.
- Any networking beyond an opt-in update check. No telemetry.