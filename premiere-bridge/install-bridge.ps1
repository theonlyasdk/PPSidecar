# Installs the PPSidecar Auto-Import Bridge into Adobe Premiere Pro (CEP)
$ErrorActionPreference = "Stop"

$src = Split-Path -Parent $MyInvocation.MyCommand.Path
$dest = Join-Path $env:APPDATA "Adobe\CEP\extensions\com.asdk.ppsidecar.bridge"

# Enable unsigned CEP extensions for Premiere Pro (CSXS 10, 11, 12)
foreach ($ver in @("10", "11", "12")) {
  $key = "HKCU:\Software\Adobe\CSXS.$ver"
  if (-not (Test-Path $key)) {
    New-Item -Path $key -Force | Out-Null
  }
  Set-ItemProperty -Path $key -Name "PlayerDebugMode" -Value "1" -Type String
}

if (Test-Path $dest) {
  Remove-Item -Path $dest -Recurse -Force
}
New-Item -Path $dest -ItemType Directory -Force | Out-Null

Copy-Item -Path (Join-Path $src "CSXS") -Destination (Join-Path $dest "CSXS") -Recurse -Force
Copy-Item -Path (Join-Path $src "index.html") -Destination $dest -Force
Copy-Item -Path (Join-Path $src "client.js") -Destination $dest -Force
Copy-Item -Path (Join-Path $src "host.jsx") -Destination $dest -Force

Write-Host "Installed PPSidecar Bridge to: $dest" -ForegroundColor Green
Write-Host "Restart Adobe Premiere Pro, then open: Window -> Extensions -> PPSidecar Bridge" -ForegroundColor Cyan
