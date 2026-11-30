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

## Updates (signed) and releases

Installers for **both** apps are published to the public Releases of
**krnlnll/ChessReleases**. This repo (ChessForge) is the desktop source; the Android
app's source is **krnlnll/ChessForgeAPP**, which is no longer a release host.

- The desktop updater is **off by default** (Settings → Data & updates). When
  on, the Rust updater plugin reads
  `https://github.com/krnlnll/ChessReleases/releases/latest/download/latest.json`
  (GitHub serves release files from its download CDN). That is the only network
  request the app makes; no telemetry.
- Every update is signed. The public key is in `src-tauri/tauri.conf.json`
  (`plugins.updater.pubkey`); the plugin refuses an installer whose signature
  does not match it.
- The private key is **not** in git. It was generated with
  `npx tauri signer generate -w %USERPROFILE%\.tauri\chessforge-updater.key`
  and lives only on your machine and in the `TAURI_SIGNING_PRIVATE_KEY` repo
  secret. Losing it means existing installs can no longer verify new updates.

### Publishing a release

1. Bump `version` in `src-tauri/tauri.conf.json` (and the Android app's).
2. Push a tag `v<version>` (or run the `release` workflow by hand with that tag).
3. `.github/workflows/release.yml` builds the signed Windows installer plus
   `latest.json` (tauri-action) and the signed APK from krnlnll/ChessForgeAPP,
   and uploads all of them to that tag's release in krnlnll/ChessReleases.

Secrets the workflow needs (Settings → Secrets → Actions of this repo):
`SCRIPTS_RELEASE_TOKEN` (fine-grained token with Contents read/write on
krnlnll/ChessReleases), `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`
(empty for the current key), `ANDROID_KEYSTORE_BASE64`,
`ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`.

Android has no in-app updater: users download the new APK from the same
release page.
