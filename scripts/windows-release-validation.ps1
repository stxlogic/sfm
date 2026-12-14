# Run on the disposable Windows release runner (installs both packages and creates a share and volume).
$ErrorActionPreference = 'Stop'
$scratch = Join-Path $env:RUNNER_TEMP "sfm-validation-$([guid]::NewGuid().ToString('N'))"
$shareRoot = New-Item -ItemType Directory -Path (Join-Path $scratch 'share') -Force
$shareName = Split-Path $scratch -Leaf
$vhd = Join-Path $scratch 'second.vhd'
$diskScript = Join-Path $scratch 'diskpart.txt'
$volumeLabel = 'SFM-' + [guid]::NewGuid().ToString('N').Substring(0, 8)
$drive = $null

function Invoke-CheckedProcess($File, $Arguments) {
    $process = Start-Process -FilePath $File -ArgumentList $Arguments -WindowStyle Hidden -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "$File exited with code $($process.ExitCode)." }
}

function Test-InstalledSfm($InstallType, $InstallDir) {
    $executable = Join-Path $InstallDir 'sfm.exe'
    if (-not (Test-Path -LiteralPath $executable -PathType Leaf)) {
        throw "Installed SFM executable missing: $executable"
    }
    Write-Host "Running $InstallType installed Windows smoke: $executable"
    npm.cmd run test:windows:smoke -- $executable
    if ($LASTEXITCODE -ne 0) { throw "$InstallType installed Windows smoke failed: $executable" }
    # Keep the second installer smoke independent on this disposable runner.
    $profile = Join-Path ([Environment]::GetFolderPath('ApplicationData')) 'com.stxlogic.sfm'
    if (Test-Path -LiteralPath $profile) {
        Rename-Item -LiteralPath $profile -NewName "sfm-validation-$([guid]::NewGuid().ToString('N'))"
    }
}

try {
    Start-Service LanmanServer
    $account = [Security.Principal.WindowsIdentity]::GetCurrent().Name
    New-SmbShare -Name $shareName -Path $shareRoot.FullName -FullAccess $account | Out-Null
    $env:SFM_SMOKE_SMB_UNC = "\\localhost\$shareName"
    $drive = 90..69 | ForEach-Object { [string][char]$_ } |
        Where-Object { -not (Get-PSDrive -Name $_ -ErrorAction SilentlyContinue) } | Select-Object -First 1
    if (-not $drive) { throw 'No free drive letter for the SMB fixture.' }
    New-PSDrive -Name $drive -PSProvider FileSystem -Root $env:SFM_SMOKE_SMB_UNC -Persist -Scope Global | Out-Null
    $env:SFM_SMOKE_SMB_MAPPED = "${drive}:\"
    $env:SFM_SMOKE_REQUIRE_FIXTURES = '1'

    @(
        "create vdisk file=`"$vhd`" maximum=128 type=expandable"
        "select vdisk file=`"$vhd`""
        'attach vdisk'
        'create partition primary'
        "format fs=ntfs quick label=$volumeLabel"
        'assign'
    ) | Set-Content -LiteralPath $diskScript -Encoding ASCII
    diskpart.exe /s $diskScript
    if ($LASTEXITCODE -ne 0) { throw 'DiskPart could not create the second-volume fixture.' }
    $volume = Get-Volume -FileSystemLabel $volumeLabel
    if (-not $volume.DriveLetter) { throw 'The second-volume fixture has no drive letter.' }
    $env:SFM_TEST_SECOND_VOLUME = "$($volume.DriveLetter):\"
    $result = cargo test --locked --manifest-path src-tauri/Cargo.toml cross_volume_move_preserves_sources_on_conflict_and_cancellation -- --ignored
    $result | Write-Host
    if ($LASTEXITCODE -ne 0 -or -not ($result -match 'test result: ok\. 1 passed; 0 failed;')) {
        throw 'The second-volume Move test did not pass.'
    }

    $msi = @(Get-ChildItem src-tauri/target/release/bundle/msi -Filter '*.msi')
    $nsis = @(Get-ChildItem src-tauri/target/release/bundle/nsis -Filter '*.exe')
    if ($msi.Count -ne 1 -or $nsis.Count -ne 1) { throw 'Expected one MSI and one NSIS installer.' }
    $msiDir = Join-Path $scratch 'msi'
    $nsisDir = Join-Path $scratch 'nsis'
    Invoke-CheckedProcess msiexec.exe "/i `"$($msi[0].FullName)`" /qn /norestart INSTALLDIR=`"$msiDir`""
    try {
        Test-InstalledSfm 'MSI' $msiDir
    } finally {
        Invoke-CheckedProcess msiexec.exe "/x `"$($msi[0].FullName)`" /qn /norestart"
    }
    # NSIS requires /D= to be last and unquoted, even when the path contains spaces.
    Invoke-CheckedProcess $nsis[0].FullName "/S /D=$nsisDir"
    Test-InstalledSfm 'NSIS' $nsisDir
} finally {
    if ($drive -and (Get-PSDrive -Name $drive -ErrorAction SilentlyContinue)) {
        Remove-PSDrive -Name $drive
    }
    if (Get-SmbShare -Name $shareName -ErrorAction SilentlyContinue) {
        Remove-SmbShare -Name $shareName -Force
    }
    if (Test-Path -LiteralPath $vhd) {
        @("select vdisk file=`"$vhd`"", 'detach vdisk') | Set-Content -LiteralPath $diskScript -Encoding ASCII
        diskpart.exe /s $diskScript
        if ($LASTEXITCODE -ne 0) { throw 'DiskPart could not detach the validation volume.' }
    }
}
