# Verify built Windows installer artifacts on the release runner.
$ErrorActionPreference = 'Stop'

$msi = @(Get-ChildItem src-tauri/target/release/bundle/msi -Filter '*.msi')
$nsis = @(Get-ChildItem src-tauri/target/release/bundle/nsis -Filter '*.exe')

if ($msi.Count -ne 1) { throw "Expected one MSI installer, found $($msi.Count)." }
if ($nsis.Count -ne 1) { throw "Expected one NSIS installer, found $($nsis.Count)." }
if ($msi[0].Length -le 0) { throw "MSI installer is empty: $($msi[0].FullName)" }
if ($nsis[0].Length -le 0) { throw "NSIS installer is empty: $($nsis[0].FullName)" }

Write-Host "Verified MSI: $($msi[0].FullName)"
Write-Host "Verified NSIS: $($nsis[0].FullName)"
