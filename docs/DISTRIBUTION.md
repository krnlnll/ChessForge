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

## Updates (signed, opt-in)

Installers and the update manifest are published to the **Releases of
[krnlnll/ChessReleases](https://github.com/krnlnll/ChessReleases/releases)**. This repository
(`krnlnll/ChessForge`) holds the desktop source and the release workflow;
`krnlnll/ChessForgeAPP` is the Android app's source repository (it is not a
release host).

- The updater (Tauri's `tauri-plugin-updater`) is **off by default**. Settings →
  Data → "Check for updates" turns it on. It then reads one file,
  `https://github.com/krnlnll/ChessReleases/releases/latest/download/latest.json`, at
  start and on "Check now". No other host is contacted for updates; no telemetry.
- Every download is verified against the public key in `src-tauri/tauri.conf.json`
  (`plugins.updater.pubkey`) before it installs; a file with a bad signature is
  refused. The **private key never goes into git**: it was generated with
  `npx tauri signer generate` into `%USERPROFILE%\.chessforge-signing\` on the
  maintainer's PC and lives in CI only as a repository secret.

### Publishing a version

1. Bump the version in `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` and
   `package.json` (the same number, higher than the last release).
2. Commit, then tag and push: `git tag v0.2.0` and `git push origin v0.2.0`.
3. `.github/workflows/release.yml` runs the tests, builds the Windows installer
   (NSIS), signs it with the updater key and creates release `v0.2.0` in
   krnlnll/ChessReleases with the installer, its `.sig` and `latest.json`.

Secrets the workflow needs (this repository → Settings → Secrets and variables →
Actions):

| secret | value |
|---|---|
| `TAURI_SIGNING_PRIVATE_KEY` | the contents of `%USERPROFILE%\.chessforge-signing\updater.key` |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | the contents of `updater.key.password.txt` in the same folder |
| `SCRIPTS_RELEASE_TOKEN` | a fine-grained personal access token with access to **only** `krnlnll/ChessReleases`, permission "Contents: Read and write" |

Losing the private key means installed copies can no longer update themselves
(they would need a manual reinstall), so keep a copy in a password manager.

The Android APK is not built here: `krnlnll/ChessForgeAPP` has no source yet. When
it does, its own workflow should publish the signed APK to the same
krnlnll/ChessReleases release (same kind of token; its keystore as a secret there).
