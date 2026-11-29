# ChessForge mods

A mod is a folder with a `mod.json`. It can add **pieces**, **boards** (with variant
rules), **engine presets**, **themes**, **piece-art sets** and **roundtable
personalities** — all as JSON (+ SVG art). No code, no rebuild.

The full, up-to-date reference is the developer guide:
[`docs/DEVELOPER-GUIDE.md`](../docs/DEVELOPER-GUIDE.md). The same guide is inside the
app under **Settings → Developers and mods**, where you can read it or save it as one
`.md` file to hand to a person or an AI assistant.

Quick start:

1. Copy an example folder from here (for instance `alien-ufo` or `engine-ladder`) into
   your user mods folder (shown in the app under **Mods**) and rename its `id`.
2. Edit the JSON files.
3. Press **Mods → Reload mods**. Files with errors are listed with the reason and
   skipped; they never crash the app.

## Licenses of the example mods

All art in these example mods and in the app itself (including the built-in piece
sets) is original work made for ChessForge (no third-party assets). Fonts and icons
are listed in `CREDITS.md`.
