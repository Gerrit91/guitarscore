<#
.SYNOPSIS
  Opens every Guitar Pro file in a folder in a fresh Guitar Pro, one after the other, and
  records whether Guitar Pro crashed, hung or showed a dialog, with a screenshot of each.

.DESCRIPTION
  For checking GuitarScore's saves in the real Guitar Pro (Windows). For each file:
  every running Guitar Pro is closed, the file is opened as a double-click opens it (with
  the program Windows opens that file type with; or with -GuitarPro), the script waits,
  then notes:
    crashed     Guitar Pro exited, or Windows' crash reporter (WerFault) came up for it
    hung        Guitar Pro stopped responding
    dialog      Guitar Pro shows a window besides its main one (an error, a warning, ...)
    not loaded  no Guitar Pro window has the file's name in its title (still the start
                page: Guitar Pro did not take the file)
    opened      none of these
  Then, for an opened file, it presses Space to play and reads Windows' peak meter for
  Guitar Pro's own audio for -ListenSeconds, then presses Space again to stop:
    plays       Guitar Pro's audio went above -Threshold (its peak is noted)
    silent      it stayed below: the file opened but nothing was heard
    plays (device), silent (device)
                Guitar Pro had no Windows audio session of its own (an ASIO output, say):
                the whole output device's meter was read instead, so other programs count
    no meter    Windows' meter could not be read
  The screenshot is taken while it plays (the main window maximized). Results go to
  results.csv and screenshots\ in the output folder; nothing else is changed.

  For the sound check, switch Guitar Pro's metronome and count-in off (they would sound
  even if the tracks were silent), keep other programs quiet, and leave the volume up:
  the meter reads after Windows' volume. A song that starts with a long rest may need a
  longer -ListenSeconds. -ListenSeconds 0 skips the sound check.

  Guitar Pro 5 works too: by default Windows opens .gp5 files with it when it is
  installed. Its process (GP5.exe) is found like Guitar Pro 6-8's (GuitarPro*.exe); with
  -GuitarPro, the process of that program is watched as well. Guitar Pro 5 starts slowly
  behind its splash screen: give it -WaitSeconds 40.

  Between files Guitar Pro is closed as its close button closes it, and what it asks on
  the way out is answered (save changes: no; a new version: no / later); only a Guitar
  Pro still running after -CloseSeconds is ended by force. Ended by force, Guitar Pro 5
  asks on its next start whether to restore its last backup: the script answers no (the
  Answered column says so) and goes on to the file.

  Keep the PC unlocked while it runs (a locked screen gives black screenshots); the
  script keeps it from going to sleep.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File guitar-pro-check.ps1 -Folder "$env:USERPROFILE\Dropbox\guitarscore-gp-reference\ours"

.EXAMPLE
  # A given Guitar Pro instead of the one Windows opens .gp files with, a longer wait:
  powershell -ExecutionPolicy Bypass -File guitar-pro-check.ps1 -Folder D:\check -GuitarPro "C:\Program Files\Arobas Music\Guitar Pro 8\GuitarPro.exe" -WaitSeconds 30

.EXAMPLE
  # Go on with a run that was stopped: the files already in results.csv are skipped
  # (give the same -Folder and -Out as before):
  powershell -ExecutionPolicy Bypass -File guitar-pro-check.ps1 -Folder D:\check -Continue

.EXAMPLE
  # GP5 files in Guitar Pro 5 (which Windows opens .gp5 files with), with time to start:
  powershell -ExecutionPolicy Bypass -File guitar-pro-check.ps1 -Folder D:\gp5 -WaitSeconds 40
#>
param(
    [Parameter(Mandatory = $true)][string]$Folder,
    [string]$GuitarPro = "",
    [int]$WaitSeconds = 20,
    [int]$CloseSeconds = 20,
    [int]$ListenSeconds = 12,
    [double]$Threshold = 0.001,
    [string]$Out = "",
    [switch]$Continue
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
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool EnumChildWindows(IntPtr parent, EnumProc proc, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out Rect rect);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hWnd, uint msg, IntPtr wParam, IntPtr lParam);
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    const uint WM_CLOSE = 0x0010;
    const uint BM_CLICK = 0x00F5;

    static string Text(IntPtr hWnd) {
        var text = new StringBuilder(512);
        GetWindowText(hWnd, text, 512);
        return text.ToString();
    }

    // The visible top-level windows of process `pid` that have a title and a size.
    // Delphi programs (Guitar Pro 5) keep an application window of no size, titled like
    // the program: it is no dialog, so it is left out.
    public static List<IntPtr> Windows(uint pid) {
        var found = new List<IntPtr>();
        EnumWindows(delegate (IntPtr hWnd, IntPtr lParam) {
            uint owner;
            GetWindowThreadProcessId(hWnd, out owner);
            if (owner == pid && IsWindowVisible(hWnd) && Text(hWnd).Length > 0) {
                Rect rect;
                if (GetWindowRect(hWnd, out rect) && rect.Right - rect.Left > 1 && rect.Bottom - rect.Top > 1) {
                    found.Add(hWnd);
                }
            }
            return true;
        }, IntPtr.Zero);
        return found;
    }

    // The titles of those windows.
    public static List<string> Titles(uint pid) {
        var titles = new List<string>();
        foreach (var hWnd in Windows(pid)) { titles.Add(Text(hWnd)); }
        return titles;
    }

    public static string Title(IntPtr hWnd) { return Text(hWnd); }

    // Clicks the first button of `dialog` whose caption (without its & accelerator) is
    // one of `captions`, trying them in order; returns the caption clicked, or null.
    public static string Click(IntPtr dialog, string[] captions) {
        var buttons = new List<KeyValuePair<IntPtr, string>>();
        EnumChildWindows(dialog, delegate (IntPtr hWnd, IntPtr lParam) {
            if (IsWindowVisible(hWnd)) {
                buttons.Add(new KeyValuePair<IntPtr, string>(hWnd, Text(hWnd).Replace("&", "").Trim()));
            }
            return true;
        }, IntPtr.Zero);
        foreach (var caption in captions) {
            foreach (var button in buttons) {
                if (string.Equals(button.Value, caption, StringComparison.OrdinalIgnoreCase)) {
                    PostMessage(button.Key, BM_CLICK, IntPtr.Zero, IntPtr.Zero);
                    return button.Value;
                }
            }
        }
        return null;
    }

    public static void Close(IntPtr hWnd) { PostMessage(hWnd, WM_CLOSE, IntPtr.Zero, IntPtr.Zero); }

    // What to answer while Guitar Pro closes: not saving, no update, no restore.
    public static readonly string[] Decline = {
        "Nein", "No", "Sp\u00e4ter", "Later", "Nicht jetzt", "Not now", "Ignorieren", "Ignore",
        "Schlie\u00dfen", "Close", "OK" };
    // What to answer when Guitar Pro starts and asks to restore its last backup (it was
    // not closed properly the time before).
    public static readonly string[] NoRestore = { "Nein", "No" };
}
"@

# Windows' audio peak meters (Core Audio): one program's audio session, or the whole
# default output device. Only the methods called are typed; the others hold their place in
# the interface's method table.
Add-Type @"
using System;
using System.Runtime.InteropServices;
[ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IGpDeviceEnumerator {
    [PreserveSig] int EnumAudioEndpoints();
    [PreserveSig] int GetDefaultAudioEndpoint(int dataFlow, int role, out IGpDevice device);
}
[ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IGpDevice {
    [PreserveSig] int Activate(ref Guid iid, int context, IntPtr parameters, [MarshalAs(UnmanagedType.IUnknown)] out object result);
}
[ComImport, Guid("77AA99A0-1BD6-484F-8BC7-2C654C9A9B6F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IGpSessionManager2 {
    [PreserveSig] int GetAudioSessionControl();
    [PreserveSig] int GetSimpleAudioVolume();
    [PreserveSig] int GetSessionEnumerator(out IGpSessionEnumerator sessions);
}
[ComImport, Guid("E2F5BB11-0570-40CA-ACDD-3AA01277DEE8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IGpSessionEnumerator {
    [PreserveSig] int GetCount(out int count);
    [PreserveSig] int GetSession(int index, [MarshalAs(UnmanagedType.IUnknown)] out object session);
}
[ComImport, Guid("BFB7FF88-7239-4FC9-8FA2-07C950BE9C6D"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IGpSessionControl2 {
    [PreserveSig] int GetState();
    [PreserveSig] int GetDisplayName();
    [PreserveSig] int SetDisplayName();
    [PreserveSig] int GetIconPath();
    [PreserveSig] int SetIconPath();
    [PreserveSig] int GetGroupingParam();
    [PreserveSig] int SetGroupingParam();
    [PreserveSig] int RegisterAudioSessionNotification();
    [PreserveSig] int UnregisterAudioSessionNotification();
    [PreserveSig] int GetSessionIdentifier();
    [PreserveSig] int GetSessionInstanceIdentifier();
    [PreserveSig] int GetProcessId(out uint pid);
}
[ComImport, Guid("C02216F6-8C67-4B5B-9D00-D008E73E0064"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IGpMeter {
    [PreserveSig] int GetPeakValue(out float peak);
}
[ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")]
class GpDeviceEnumeratorClass { }
public static class GpCheckAudio {
    const int CLSCTX_ALL = 23;
    static IGpDevice Output() {
        var enumerator = (IGpDeviceEnumerator)(new GpDeviceEnumeratorClass());
        IGpDevice device;
        // eRender, eMultimedia: the default output device.
        Marshal.ThrowExceptionForHR(enumerator.GetDefaultAudioEndpoint(0, 1, out device));
        return device;
    }
    static object Meter(IGpDevice device) {
        Guid iid = typeof(IGpMeter).GUID;
        object meter;
        Marshal.ThrowExceptionForHR(device.Activate(ref iid, CLSCTX_ALL, IntPtr.Zero, out meter));
        return meter;
    }
    // The peak meters of the audio sessions of the processes whose name starts with
    // `prefix` (a program may play from a helper process), on the default output device.
    public static object[] SessionMeters(string prefix) {
        var meters = new System.Collections.Generic.List<object>();
        var device = Output();
        Guid iid = typeof(IGpSessionManager2).GUID;
        object manager;
        Marshal.ThrowExceptionForHR(device.Activate(ref iid, CLSCTX_ALL, IntPtr.Zero, out manager));
        IGpSessionEnumerator sessions;
        Marshal.ThrowExceptionForHR(((IGpSessionManager2)manager).GetSessionEnumerator(out sessions));
        int count;
        Marshal.ThrowExceptionForHR(sessions.GetCount(out count));
        for (int index = 0; index < count; index++) {
            object session;
            if (sessions.GetSession(index, out session) != 0) { continue; }
            uint pid;
            if (((IGpSessionControl2)session).GetProcessId(out pid) != 0 || pid == 0) { continue; }
            string name;
            try { name = System.Diagnostics.Process.GetProcessById((int)pid).ProcessName; }
            catch (ArgumentException) { continue; }
            if (name.StartsWith(prefix, StringComparison.OrdinalIgnoreCase)) {
                meters.Add(session);
            }
        }
        return meters.ToArray();
    }
    // The whole default output device's peak meter.
    public static object DeviceMeter() { return Meter(Output()); }
    // The highest of `meters`' peaks right now (0 to 1).
    public static float Peak(object[] meters) {
        float highest = 0;
        foreach (var meter in meters) {
            float peak;
            if (((IGpMeter)meter).GetPeakValue(out peak) == 0 && peak > highest) { highest = peak; }
        }
        return highest;
    }
}
"@

# Process names of Guitar Pro: 6-8 run as GuitarPro*.exe, 5 as GP5.exe (4 as GP4.exe).
$script:Names = @("GuitarPro*", "GP5*", "GP4*")

function Test-GuitarProName([string]$name) {
    foreach ($pattern in $script:Names) { if ($name -like $pattern) { return $true } }
    return $false
}

function Get-GuitarPro {
    Get-Process -ErrorAction SilentlyContinue | Where-Object { Test-GuitarProName $_.ProcessName }
}

# Ends every Guitar Pro at once. Killing skips Guitar Pro's own closing, so nothing it
# would ask on the way out (save changes? Guitar Pro 5's "a new version is available")
# comes up. A window Guitar Pro starts as a program of its own (an update notice, a
# helper) is ended too: every process a Guitar Pro started, before and after the kill.
# Closes every Guitar Pro the way its close button does, answering what it asks on the way
# out (save changes: no; Guitar Pro 5's "a new version is available": no / later), so it
# ends properly: killed, Guitar Pro 5 asks on its next start to restore a backup and does
# not load the file. A Guitar Pro still running after -CloseSeconds is ended by force.
function Close-GuitarPro {
    $running = @(Get-GuitarPro)
    if ($running.Count -eq 0) { return }
    $ids = @($running | ForEach-Object { [uint32]$_.Id })
    foreach ($id in $ids) { foreach ($window in [GpCheckWin]::Windows($id)) { [GpCheckWin]::Close($window) } }
    $deadline = (Get-Date).AddSeconds($CloseSeconds)
    $nextClose = (Get-Date).AddSeconds(5)
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Milliseconds 500
        $alive = @(Get-GuitarPro)
        if ($alive.Count -eq 0) { break }
        # Dialogs of Guitar Pro and of anything it started (an update notice may be its
        # own program).
        $owners = @($alive | ForEach-Object { [uint32]$_.Id })
        $owners += @(Get-CimInstance Win32_Process -ErrorAction SilentlyContinue |
            Where-Object { $owners -contains [uint32]$_.ParentProcessId } |
            ForEach-Object { [uint32]$_.ProcessId })
        $again = (Get-Date) -ge $nextClose
        foreach ($id in $owners) {
            foreach ($window in [GpCheckWin]::Windows($id)) {
                $clicked = [GpCheckWin]::Click($window, [GpCheckWin]::Decline)
                if (-not $clicked -and $again) { [GpCheckWin]::Close($window) }
            }
        }
        if ($again) { $nextClose = (Get-Date).AddSeconds(5) }
    }
    Stop-GuitarPro
}

function Stop-GuitarPro {
    $ids = @(Get-GuitarPro | ForEach-Object { $_.Id })
    $children = @()
    if ($ids.Count -gt 0) {
        $children = @(Get-CimInstance Win32_Process -ErrorAction SilentlyContinue |
            Where-Object { $ids -contains [int]$_.ParentProcessId } |
            ForEach-Object { [int]$_.ProcessId })
    }
    Get-GuitarPro | ForEach-Object { try { $_.Kill() } catch { } }
    if ($ids.Count -gt 0) {
        Start-Sleep -Milliseconds 500
        # Started while it was being closed: the parent id stays on an orphaned process.
        $children += @(Get-CimInstance Win32_Process -ErrorAction SilentlyContinue |
            Where-Object { $ids -contains [int]$_.ParentProcessId } |
            ForEach-Object { [int]$_.ProcessId })
        foreach ($child in ($children | Sort-Object -Unique)) {
            if ($child -eq $PID) { continue }
            try { Stop-Process -Id $child -Force -ErrorAction SilentlyContinue } catch { }
        }
    }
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

# Screenshots of the whole screen also with display scaling above 100 %.
[GpCheckWin]::SetProcessDPIAware() | Out-Null
if ($GuitarPro -and -not (Test-Path $GuitarPro)) { throw "No such file: $GuitarPro" }
if ($GuitarPro) { $script:Names += [System.IO.Path]::GetFileNameWithoutExtension($GuitarPro) }
$Folder = (Resolve-Path $Folder).Path
if (-not $Out) { $Out = Join-Path $Folder "guitar-pro-check" }
$shots = Join-Path $Out "screenshots"
New-Item -ItemType Directory -Force -Path $shots | Out-Null
$csv = Join-Path $Out "results.csv"

$files = Get-ChildItem -Path $Folder -File |
    Where-Object { @(".gp", ".gp3", ".gp4", ".gp5", ".gpx") -contains $_.Extension.ToLower() } |
    Sort-Object Name
if ($GuitarPro) { Write-Host "Guitar Pro: $GuitarPro" } else { Write-Host "Opening each file with the program Windows opens it with" }
Write-Host "$($files.Count) file(s) in $Folder"

# Keep the PC awake (ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED).
[GpCheckWin]::SetThreadExecutionState([uint32]"0x80000003") | Out-Null

$results = @()
# -Continue: keep the results already in results.csv and check only the files not in it
# (a run stopped halfway, the PC shut down).
if ($Continue -and (Test-Path $csv)) {
    $results = @(Import-Csv -Path $csv)
    $done = @($results | ForEach-Object { $_.File })
    $files = @($files | Where-Object { $done -notcontains $_.Name })
    Write-Host "Continuing: $($done.Count) file(s) already checked, $($files.Count) to go"
}
foreach ($file in $files) {
    Close-GuitarPro
    Write-Host -NoNewline "$($file.Name): "
    $started = Get-Date
    if ($GuitarPro) {
        Start-Process -FilePath $GuitarPro -ArgumentList "`"$($file.FullName)`"" -WorkingDirectory (Split-Path $GuitarPro) | Out-Null
    } else {
        Start-Process -FilePath $file.FullName | Out-Null
    }
    $result = "opened"
    $sound = ""
    $peak = ""
    $titles = @()
    $deadline = $started.AddSeconds($WaitSeconds)
    # The Guitar Pro that came up (a launcher may start it, so look for it by name).
    $process = $null
    while (-not $process -and (Get-Date) -lt $deadline) {
        Start-Sleep -Milliseconds 500
        $process = Get-GuitarPro | Sort-Object StartTime -Descending | Select-Object -First 1
    }
    if (-not $process) { $result = "crashed"; $deadline = $started }
    $answered = ""
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Milliseconds 500
        $process.Refresh()
        if ($process.HasExited) { $result = "crashed"; break }
        if (Test-CrashReporter $process.Id) { $result = "crashed"; break }
        # Guitar Pro 5, not closed properly the time before, asks first whether to restore
        # its last backup ("Warnung" with Ja / Nein): no, so it goes on to the file.
        if (-not $answered) {
            foreach ($window in [GpCheckWin]::Windows([uint32]$process.Id)) {
                $title = [GpCheckWin]::Title($window)
                if ($title -eq "Warnung" -or $title -eq "Warning") {
                    $clicked = [GpCheckWin]::Click($window, [GpCheckWin]::NoRestore)
                    if ($clicked) { $answered = "$title`: $clicked" }
                }
            }
        }
    }
    if ($result -eq "opened") {
        $process.Refresh()
        if (-not $process.Responding) { $result = "hung" }
        $titles = @([GpCheckWin]::Titles([uint32]$process.Id))
        if ($titles.Count -gt 1) { $result = "dialog" }
        elseif (-not ($titles | Where-Object { $_.Contains($file.BaseName) })) { $result = "not loaded" }
        if ($process.MainWindowHandle -ne [IntPtr]::Zero) {
            [GpCheckWin]::ShowWindow($process.MainWindowHandle, 3) | Out-Null
            [GpCheckWin]::SetForegroundWindow($process.MainWindowHandle) | Out-Null
            Start-Sleep -Seconds 2
        }
    }
    $shot = Join-Path $shots ($file.BaseName + ".png")
    $shotTaken = $false
    if ($result -eq "opened" -and $ListenSeconds -gt 0) {
        # Play, read the meter while it plays, take the screenshot halfway, stop.
        $meters = @()
        try { $meters = @([GpCheckAudio]::SessionMeters($process.ProcessName)) } catch { $meters = @() }
        [System.Windows.Forms.SendKeys]::SendWait(" ")
        $highest = 0.0
        $listenStarted = Get-Date
        $listenEnd = $listenStarted.AddSeconds($ListenSeconds)
        while ((Get-Date) -lt $listenEnd) {
            Start-Sleep -Milliseconds 100
            # Guitar Pro may open its audio session only when it starts playing.
            if ($meters.Count -eq 0) {
                try { $meters = @([GpCheckAudio]::SessionMeters($process.ProcessName)) } catch { $meters = @() }
            }
            if ($meters.Count -gt 0) {
                $now = [GpCheckAudio]::Peak($meters)
                if ($now -gt $highest) { $highest = $now }
            }
            if (-not $shotTaken -and ((Get-Date) - $listenStarted).TotalSeconds -ge ($ListenSeconds / 2)) {
                try { Save-Screenshot $shot; $shotTaken = $true } catch { }
            }
        }
        if ($meters.Count -eq 0) {
            # No session of its own: the whole output device, a few seconds more.
            try {
                $device = @([GpCheckAudio]::DeviceMeter())
                $deviceEnd = (Get-Date).AddSeconds([math]::Min($ListenSeconds, 5))
                while ((Get-Date) -lt $deviceEnd) {
                    Start-Sleep -Milliseconds 100
                    $now = [GpCheckAudio]::Peak($device)
                    if ($now -gt $highest) { $highest = $now }
                }
                if ($highest -gt $Threshold) { $sound = "plays (device)" } else { $sound = "silent (device)" }
            } catch { $sound = "no meter" }
        } elseif ($highest -gt $Threshold) {
            $sound = "plays"
        } else {
            $sound = "silent"
        }
        $peak = [math]::Round($highest, 4)
        [System.Windows.Forms.SendKeys]::SendWait(" ")
        Start-Sleep -Milliseconds 500
    }
    if (-not $shotTaken) {
        try { Save-Screenshot $shot } catch { $shot = "" }
    }
    $seconds = [math]::Round(((Get-Date) - $started).TotalSeconds, 1)
    $heard = ""
    if ($sound) { $heard = ", $sound (peak $peak)" }
    $note = ""
    if ($answered) { $note = " [answered $answered]" }
    Write-Host "$result$heard ($seconds s) $($titles -join ' | ')$note"
    $results += [pscustomobject]@{
        File       = $file.Name
        Result     = $result
        Sound      = $sound
        Peak       = $peak
        Seconds    = $seconds
        Windows    = ($titles -join " | ")
        Answered   = $answered
        Screenshot = $shot
    }
    $results | Export-Csv -Path $csv -NoTypeInformation -Encoding UTF8
}
Close-GuitarPro
[GpCheckWin]::SetThreadExecutionState([uint32]"0x80000000") | Out-Null

Write-Host ""
$results | Group-Object Result | ForEach-Object { Write-Host "$($_.Count) $($_.Name)" }
if ($ListenSeconds -gt 0) {
    $results | Where-Object { $_.Sound } | Group-Object Sound |
        ForEach-Object { Write-Host "$($_.Count) $($_.Name)" }
    $results | Where-Object { $_.Sound -like "silent*" } |
        ForEach-Object { Write-Host "  silent: $($_.File)" }
}
Write-Host "Results: $csv"
