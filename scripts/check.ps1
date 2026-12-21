# Relative-path M0 verification entry script (Windows PowerShell).
# Safe to run from any working directory; resolves workspace root relative to this script.
$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent $PSScriptRoot
Push-Location $Root
try {
    cargo test --workspace --offline
    cargo run --offline --bin xingshu -- run-m0 --scenario all
    cargo run --offline --bin xingshu -- replay-check --scenario all
}
finally {
    Pop-Location
}
