<#
.SYNOPSIS
  Opens every Guitar Pro file in a folder in a fresh Guitar Pro, one after the other, and
  records whether Guitar Pro crashed, hung or showed a dialog, with a screenshot of each.

.DESCRIPTION
  For checking GuitarScore's saves in the real Guitar Pro (Windows). For each file:
  every running Guitar Pro is closed, Guitar Pro is started with the file, the script
  waits, then notes:
    crashed   Guitar Pro exited, or Windows' crash reporter (WerFault) came up for it
    hung      Guitar Pro stopped responding
    dialog    Guitar Pro shows a window besides its main one (an error, a warning, ...)
    opened    none of these
  and saves a screenshot of the screen (the main window maximized). Results go to
  results.csv and screenshots\ in the output folder; nothing else is changed.

  Keep the PC unlocked while it runs (a locked screen gives black screenshots); the
  script keeps it from going to sleep.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File guitar-pro-check.ps1 -Folder "$env:USERPROFILE\Dropbox\guitarscore-gp-reference\ours"

.EXAMPLE
  # Another Guitar Pro, a longer wait for big files:
  powershell -ExecutionPolicy Bypass -File guitar-pro-check.ps1 -Folder D:\check -GuitarPro "C:\Program Files\Arobas Music\Guitar Pro 8\GuitarPro.exe" -WaitSeconds 30
#>
param(
    [Parameter(Mandatory = $true)][string]$Folder,
    [string]$GuitarPro = "",
    [int]$WaitSeconds = 20,
    [string]$Out = ""
)

$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class GpCheckWin {
    public delegate bool EnumProc(IntPtr hWnd, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc proc, IntPtr lParam);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr hWnd, StringBuilder text, int max);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int cmd);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("kernel32.dll")] public static extern uint SetThreadExecutionState(uint flags);
    // The titles of the visible top-level windows of process `pid`.
    public static List<string> Titles(uint pid) {
        var titles = new List<string>();
        EnumWindows(delegate (IntPtr hWnd, IntPtr lParam) {
            uint owner;
            GetWindowThreadProcessId(hWnd, out owner);
            if (owner == pid && IsWindowVisible(hWnd)) {
                var text = new StringBuilder(512);
                GetWindowText(hWnd, text, 512);
                if (text.Length > 0) { titles.Add(text.ToString()); }
            }
            return true;
        }, IntPtr.Zero);
        return titles;
    }
}
"@

function Find-GuitarPro {
    $roots = @($env:ProgramFiles, ${env:ProgramFiles(x86)}) | Where-Object { $_ }
    foreach ($root in $roots) {
        $dir = Join-Path $root "Arobas Music"
        if (Test-Path $dir) {
            $exe = Get-ChildItem -Path $dir -Recurse -Filter "GuitarPro*.exe" -ErrorAction SilentlyContinue |
                Sort-Object FullName -Descending | Select-Object -First 1
            if ($exe) { return $exe.FullName }
        }
    }
    return $null
}

function Stop-GuitarPro {
    Get-Process -ErrorAction SilentlyContinue |
        Where-Object { $_.ProcessName -like "GuitarPro*" } |
        ForEach-Object { try { $_.Kill() } catch { } }
    Get-Process -Name "WerFault" -ErrorAction SilentlyContinue |
        ForEach-Object { try { $_.Kill() } catch { } }
    Start-Sleep -Seconds 2
}

# Whether Windows' crash reporter is running for process `id`.
function Test-CrashReporter([int]$id) {
    $reporters = Get-CimInstance Win32_Process -Filter "Name='WerFault.exe'" -ErrorAction SilentlyContinue
    foreach ($reporter in $reporters) {
        if ($reporter.CommandLine -match "-p\s+$id(\s|$)") { return $true }
    }
    return $false
}

function Save-Screenshot([string]$path) {
    $bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bitmap = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
    $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    $graphics.Dispose()
    $bitmap.Dispose()
}

if (-not $GuitarPro) { $GuitarPro = Find-GuitarPro }
if (-not $GuitarPro -or -not (Test-Path $GuitarPro)) {
    throw "Guitar Pro not found; give its .exe with -GuitarPro"
}
$Folder = (Resolve-Path $Folder).Path
if (-not $Out) { $Out = Join-Path $Folder "guitar-pro-check" }
$shots = Join-Path $Out "screenshots"
New-Item -ItemType Directory -Force -Path $shots | Out-Null
$csv = Join-Path $Out "results.csv"

$files = Get-ChildItem -Path $Folder -File |
    Where-Object { @(".gp", ".gp3", ".gp4", ".gp5", ".gpx") -contains $_.Extension.ToLower() } |
    Sort-Object Name
Write-Host "Guitar Pro: $GuitarPro"
Write-Host "$($files.Count) file(s) in $Folder"

# Keep the PC awake (ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED).
[GpCheckWin]::SetThreadExecutionState([uint32]"0x80000003") | Out-Null

$results = @()
foreach ($file in $files) {
    Stop-GuitarPro
    Write-Host -NoNewline "$($file.Name): "
    $started = Get-Date
    $process = Start-Process -FilePath $GuitarPro -ArgumentList "`"$($file.FullName)`"" -PassThru
    $result = "opened"
    $titles = @()
    $deadline = $started.AddSeconds($WaitSeconds)
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Milliseconds 500
        $process.Refresh()
        if ($process.HasExited) { $result = "crashed"; break }
        if (Test-CrashReporter $process.Id) { $result = "crashed"; break }
    }
    if ($result -eq "opened") {
        $process.Refresh()
        if (-not $process.Responding) { $result = "hung" }
        $titles = @([GpCheckWin]::Titles([uint32]$process.Id))
        if ($titles.Count -gt 1) { $result = "dialog" }
        if ($process.MainWindowHandle -ne [IntPtr]::Zero) {
            [GpCheckWin]::ShowWindow($process.MainWindowHandle, 3) | Out-Null
            [GpCheckWin]::SetForegroundWindow($process.MainWindowHandle) | Out-Null
            Start-Sleep -Seconds 2
        }
    }
    $shot = Join-Path $shots ($file.BaseName + ".png")
    try { Save-Screenshot $shot } catch { $shot = "" }
    $seconds = [math]::Round(((Get-Date) - $started).TotalSeconds, 1)
    Write-Host "$result ($seconds s) $($titles -join ' | ')"
    $results += [pscustomobject]@{
        File       = $file.Name
        Result     = $result
        Seconds    = $seconds
        Windows    = ($titles -join " | ")
        Screenshot = $shot
    }
    $results | Export-Csv -Path $csv -NoTypeInformation -Encoding UTF8
}
Stop-GuitarPro
[GpCheckWin]::SetThreadExecutionState([uint32]"0x80000000") | Out-Null

Write-Host ""
$results | Group-Object Result | ForEach-Object { Write-Host "$($_.Count) $($_.Name)" }
Write-Host "Results: $csv"
