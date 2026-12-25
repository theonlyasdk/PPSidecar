# Build PPSidecar release binary
$ErrorActionPreference = "Stop"

$root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
Push-Location $root
try {
    # Stop running PPSidecar instances so builds/copies are never blocked by file locks
    $running = Get-Process -Name "PPSidecar", "ppsidecar" -ErrorAction SilentlyContinue
    if ($running) {
        Write-Host "Stopping running PPSidecar process(es)..." -ForegroundColor Yellow
        $running | Stop-Process -Force -ErrorAction SilentlyContinue
        $running | Wait-Process -Timeout 5 -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 200
    }

    cargo build --release
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $meta = cargo metadata --no-deps --format-version 1 | ConvertFrom-Json
    $targetDir = $meta.target_directory
    $exePath = Join-Path $targetDir "release\ppsidecar.exe"

    $binDir = Join-Path $root "bin"
    New-Item -ItemType Directory -Force -Path $binDir | Out-Null
    $destExe = Join-Path $binDir "PPSidecar.exe"

    # Double-check process isn't holding the destination binary
    $running = Get-Process -Name "PPSidecar", "ppsidecar" -ErrorAction SilentlyContinue
    if ($running) {
        $running | Stop-Process -Force -ErrorAction SilentlyContinue
        $running | Wait-Process -Timeout 5 -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 200
    }

    Copy-Item $exePath $destExe -Force
    Write-Host "Built: $destExe" -ForegroundColor Green
} finally {
    Pop-Location
}
