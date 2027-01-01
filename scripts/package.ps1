# Build a public Windows installer without machine-specific voice customisation.
if (Test-Path Env:DEEP_DIVE_NAMES) { throw 'Unset DEEP_DIVE_NAMES before packaging a public release.' }
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    cargo rustc --locked --release -p buadive-app --bin buadive -j 2 -- -C target-feature=+crt-static
    if ($LASTEXITCODE -ne 0) { throw 'Release build failed' }
    $targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $PWD 'target' }
    $app = Join-Path $targetDir 'release\buadive.exe'
    $setup = Join-Path $targetDir 'release\Deep-Dive-Setup.exe'
    Copy-Item -LiteralPath $app -Destination $setup -Force
    & $setup --version
    if ($LASTEXITCODE -ne 0) { throw 'Installer version check failed' }
    $digest = Get-FileHash -LiteralPath $setup -Algorithm SHA256
    "$($digest.Hash.ToLowerInvariant())  Deep-Dive-Setup.exe" | Set-Content -LiteralPath "$setup.sha256" -Encoding ascii
    $digest
} finally {
    Pop-Location
}
