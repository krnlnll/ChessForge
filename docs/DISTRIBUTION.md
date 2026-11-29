# Building, signing and protecting ChessForge

## Build

```
npm install
npm run tauri build
```

Installers land in `src-tauri/target/release/bundle/` (`msi/` and `nsis/` on
Windows). The example mods in `mods/` are bundled as resources.

## Engines and licenses (important if you sell the app)

- The app ships only the **internal engine**, which is original code.
- **Stockfish, Lc0, Maia are GPLv3.** Bundling their binaries inside a closed,
  sold product would oblige you to follow the GPL for that distribution. So
  ChessForge does **not** bundle them: the user installs an engine and points the
  app at the binary (Engines → Add engine). Only the path is stored.
- PlentyChess is open source (check its license before redistributing).
- **Komodo and Torch are commercial**: never bundle them.

## Antivirus false positives

The reliable fix is **code signing**, not tricks:

1. Get a certificate: a paid OV/EV code-signing certificate (best reputation), or
   a free self-signed one for testing (Windows will still warn on other PCs).
2. Configure Tauri: in `src-tauri/tauri.conf.json` →
   `bundle.windows.certificateThumbprint`, `digestAlgorithm: "sha256"`,
   `timestampUrl` (your CA's timestamp server). Or sign afterwards with
   `signtool sign /fd sha256 /tr <timestamp-url> /td sha256 <file>`.
3. Do **not** use executable packers/crypters, process injection, anti-debug or
   self-modifying code. Those are what make antivirus engines flag a program.
   ChessForge uses none of them.

## Protecting your code (honest limits)

- The front end is minified by the production build (Vite). That deters casual
  copying; it is not encryption.
- The Rust core compiles to native code (`strip = true`, LTO). Reverse
  engineering is harder, never impossible.
- The admin key is a **soft gate**: a salted SHA-256 hash stored locally. A
  determined user who controls their machine can bypass any local check. Real
  licensing would need a server (not free to run; out of scope).

## Updates

The updater is opt-in: Settings → Updates, enable it and enter your GitHub
repository (`owner/name`). The app reads `releases/latest` from the GitHub API
and offers to open the release page. Publish a release whose tag is a higher
semantic version (`v0.2.0`) with your signed installers attached. No other
network traffic and no telemetry.
