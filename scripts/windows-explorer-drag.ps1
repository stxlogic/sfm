param(
    [Parameter(Mandatory)][int]$AppPid,
    [Parameter(Mandatory)][string]$Destination
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class DesktopDrag {
    [StructLayout(LayoutKind.Sequential)]
    public struct Point { public int X, Y; }
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr window, ref Point point);
    [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr window, int x, int y, int w, int h, bool repaint);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr window, int command);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint x, uint y, uint data, UIntPtr extra);
}
'@

[void][DesktopDrag]::SetProcessDPIAware()
$screen = [Windows.Forms.Screen]::PrimaryScreen.WorkingArea
if ($screen.Width -lt 1000 -or $screen.Height -lt 560) {
    throw 'Explorer drag needs an interactive Windows desktop of at least 1000x560.'
}

$shell = New-Object -ComObject Shell.Application
$explorer = $null
$holding = $false
try {
    $normalizedDestination = [IO.Path]::GetFullPath($Destination).TrimEnd('\')
    try {
        $shell.Explore($normalizedDestination)
    } catch {
        Start-Process -FilePath "$env:SystemRoot\explorer.exe" -ArgumentList "`"$normalizedDestination`"" -PassThru | Out-Null
    }
    $deadline = [DateTime]::UtcNow.AddSeconds(15)
    do {
        $matchedWindows = @()
        try {
            foreach ($window in @($shell.Windows())) {
                try {
                    $windowPath = [IO.Path]::GetFullPath([string]$window.Document.Folder.Self.Path).TrimEnd('\')
                    if ([string]::Equals($windowPath, $normalizedDestination, [StringComparison]::OrdinalIgnoreCase)) {
                        $matchedWindows += $window
                    }
                } catch {
                    continue
                }
            }
        } catch {
            $matchedWindows = @()
        }
        $explorer = $matchedWindows | Select-Object -First 1
        if (-not $explorer) {
            try {
                $openWindows = @($shell.Windows())
                if ($openWindows.Count -eq 1) { $explorer = $openWindows[0] }
            } catch {}
        }
        if ($explorer) { break }
        Start-Sleep -Milliseconds 200
    } while ([DateTime]::UtcNow -lt $deadline)
    if (-not $explorer) { throw 'Explorer did not open the drop folder.' }

    $explorerWindow = [IntPtr][long]$explorer.HWND
    $appWindow = (Get-Process -Id $AppPid).MainWindowHandle
    [void][DesktopDrag]::ShowWindow($explorerWindow, 9)
    [void][DesktopDrag]::ShowWindow($appWindow, 9)
    if (-not [DesktopDrag]::MoveWindow($explorerWindow, ($screen.Right - 480), $screen.Top, 480, 540, $true) -or
        -not [DesktopDrag]::MoveWindow($appWindow, $screen.Left, $screen.Top, 780, 540, $true)) {
        throw 'Could not position the Explorer and SFM windows.'
    }
    [void][DesktopDrag]::SetForegroundWindow($appWindow)
    Start-Sleep -Milliseconds 400
    [Console]::WriteLine('READY')
    $point = [Console]::ReadLine()
    if (-not $point) { return }
    if ($point -notmatch '^(\d+) (\d+)$') { throw 'Missing file-card coordinates.' }
    $origin = New-Object DesktopDrag+Point
    if (-not [DesktopDrag]::ClientToScreen($appWindow, [ref]$origin)) { throw 'Could not locate the SFM client area.' }
    $startX = $origin.X + [int]$Matches[1]
    $startY = $origin.Y + [int]$Matches[2]
    $dropX = $screen.Right - 70
    $dropY = $screen.Top + 300
    [void][DesktopDrag]::SetCursorPos($startX, $startY)
    [DesktopDrag]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
    $holding = $true
    Start-Sleep -Milliseconds 150
    foreach ($step in 1..20) {
        [void][DesktopDrag]::SetCursorPos(
            [int]($startX + ($dropX - $startX) * $step / 20),
            [int]($startY + ($dropY - $startY) * $step / 20))
        Start-Sleep -Milliseconds 45
    }
    Start-Sleep -Milliseconds 750
    [DesktopDrag]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
    $holding = $false
    $copied = Join-Path $Destination 'Hello Windows.txt'
    $deadline = [DateTime]::UtcNow.AddSeconds(8)
    while (-not (Test-Path -LiteralPath $copied) -and [DateTime]::UtcNow -lt $deadline) {
        Start-Sleep -Milliseconds 100
    }
    if (-not (Test-Path -LiteralPath $copied)) { throw 'Explorer did not receive the file.' }
} finally {
    if ($holding) { [DesktopDrag]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero) }
    if ($explorer) { $explorer.Quit() }
}
