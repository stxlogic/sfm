# Verify built Windows installer artifacts on the release runner.
$ErrorActionPreference = 'Stop'

$package = Get-Content package.json -Raw | ConvertFrom-Json

$msi = @(Get-ChildItem src-tauri/target/release/bundle/msi -Filter '*.msi' |
    Where-Object { $_.Name -match [regex]::Escape([string]$package.version) })
$nsis = @(Get-ChildItem src-tauri/target/release/bundle/nsis -Filter '*.exe' |
    Where-Object { $_.Name -match [regex]::Escape([string]$package.version) })

if ($msi.Count -ne 1) { throw "Expected one MSI installer for version $($package.version), found $($msi.Count)." }
if ($nsis.Count -ne 1) { throw "Expected one NSIS installer for version $($package.version), found $($nsis.Count)." }
if ($msi[0].Length -le 0) { throw "MSI installer is empty: $($msi[0].FullName)" }
if ($nsis[0].Length -le 0) { throw "NSIS installer is empty: $($nsis[0].FullName)" }

Write-Host "Verified MSI: $($msi[0].FullName)"
Write-Host "Verified NSIS: $($nsis[0].FullName)"
