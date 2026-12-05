# Is the current engine stronger than a saved one? Builds chessforge-engine and
# chessforge-match, then plays an SPRT match against .baselines\<Baseline>.exe.
#   scripts\sprt.ps1 -Save w11                 keep the current build as baseline "w11"
#   scripts\sprt.ps1 -Baseline w10             current build vs w10 (10+0.1, SPRT [0, 5])
#   scripts\sprt.ps1 -Baseline w10 -Tc 60+0.6 -Elo1 10 -Games 4000
#   scripts\sprt.ps1 -Opponent C:\path\stockfish.exe -OpponentElo 2400 -Games 200 -Fixed
param(
    [string]$Baseline = "",
    [string]$Save = "",
    [string]$Opponent = "",
    [int]$OpponentElo = 0,
    [string]$Tc = "10+0.1",
    [int]$Games = 2000,
    [int]$Concurrency = 5,
    [double]$Elo0 = 0,
    [double]$Elo1 = 5,
    [switch]$Fixed,
    [string]$Out = ""
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$bin = Join-Path $root "src-tauri\target\release"
$baselines = Join-Path $root ".baselines"
cargo build --release --manifest-path (Join-Path $root "src-tauri\Cargo.toml") --bin chessforge-engine --bin chessforge-match --features engine-bin
if ($LASTEXITCODE -ne 0) { throw "build failed" }
$engine = Join-Path $bin "chessforge-engine.exe"
if ($Save) {
    New-Item -ItemType Directory -Force $baselines | Out-Null
    Copy-Item $engine (Join-Path $baselines "$Save.exe") -Force
    Write-Output "saved the current build as baseline '$Save'"
    exit 0
}
$b = if ($Opponent) { $Opponent } else { Join-Path $baselines "$Baseline.exe" }
if (-not (Test-Path $b)) { throw "no opponent: $b (save a baseline with -Save <name>)" }
$matchArgs = @("--a", $engine, "--b", $b, "--tc", $Tc, "--games", $Games, "--concurrency", $Concurrency, "--elo0", $Elo0, "--elo1", $Elo1)
if ($OpponentElo -gt 0) { $matchArgs += @("--b-elo", $OpponentElo) }
if ($Fixed) { $matchArgs += "--fixed" }
if ($Out) { $matchArgs += @("--out", $Out) }
& (Join-Path $bin "chessforge-match.exe") @matchArgs
