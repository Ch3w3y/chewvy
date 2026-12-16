<#
.SYNOPSIS
    Smoke test for the Windows zip produced by packaging/windows/build-zip.sh.

.DESCRIPTION
    Runs the things that can only be proven on a real Windows box:

    1. chewvy-cli starts and exits with the codes it documents on a machine with
       no Plex account and no network use: usage error 2 with no arguments,
       success with --version and with status. Status prints a JSON readiness
       report, which also proves the exe's DLL imports all resolved.
    2. chewvy.exe is a GUI-subsystem program (read from its PE header), so
       starting it never opens a console window.
    3. chewvy really starts in the *interactive* console session. A plain SSH
       session cannot create a visible window, so the app is started through an
       interactive-only scheduled task (schtasks /it) that runs as the
       console-logged-on user. It has to still be running a few seconds later,
       with no console host (conhost.exe) attached to it.
    4. It writes its log: a fresh chewvy.log under %LOCALAPPDATA%\chewvy\logs
       of the account it runs as.
    5. Unless -SkipWindowChecks: its window survives being minimised and
       restored, and closing it ends the process with exit code 0 and no crash
       report. Window handles cannot be used across sessions, so these steps
       run in a second interactive-only task (smoke-window.ps1, written next
       to this script) that reports back through smoke-window.json. The CPU
       time chewvy uses while minimised is printed, not judged.

    Still manual, because nothing here can see the screen: that the window
    draws its content (not black or white) and repaints after the restore, that
    no console window flashes up at start, signing in and browsing, playback
    and its controls, the HDR window, and the in-app update.

    The script only touches its own tasks, its own helper files and its own
    chewvy processes.

    Exit codes: 0 ok, 1 CLI check failed, 2 GUI start failed, 3 console or log
    check failed, 4 minimise/restore/close check failed.

.PARAMETER Root
    Directory holding chewvy.exe, chewvy-cli.exe and libmpv-2.dll.
    Defaults to the directory this script sits in.

.PARAMETER RunAs
    User the interactive task runs as; it must be the account logged on at the
    console, otherwise schtasks /it has no session to run in.

.PARAMETER TaskName
    Name of the scheduled task created and removed by this run.

.PARAMETER StartSeconds
    How long to wait for chewvy to appear after the task runs. A freshly
    unpacked exe is scanned by Defender first, which can take several seconds.

.PARAMETER LogDir
    Where chewvy writes chewvy.log. Defaults to %LOCALAPPDATA%\chewvy\logs of
    the RunAs account (found through its profile), which is the app's default.

.PARAMETER SkipWindowChecks
    Skip step 5 (minimise, restore and close); the app is then ended by force.

.PARAMETER MinimizedSeconds
    How long the window stays minimised before it is restored.

.PARAMETER CloseSeconds
    How long chewvy may take to exit after its window is asked to close.

.PARAMETER SoftwareGL
    For a test VM whose display adapter only offers Windows' OpenGL 1.1: Mesa's
    opengl32.dll + libgallium_wgl.dll must have been copied into Root (they are
    never part of the zip), and the app is started with GALLIUM_DRIVER=llvmpipe,
    because Mesa's default d3d12 driver fails on such adapters.
#>
[CmdletBinding()]
param(
    [string]$Root = '',
    [string]$RunAs = 'ci',
    [string]$TaskName = 'chewvy-windows-smoke',
    [int]$AliveSeconds = 5,
    [int]$StartSeconds = 20,
    [string]$LogDir = '',
    [switch]$SkipWindowChecks,
    [int]$MinimizedSeconds = 3,
    [int]$CloseSeconds = 15,
    [switch]$SoftwareGL
)

$ErrorActionPreference = 'Stop'

$ExitCli = 1
$ExitGui = 2
$ExitLogConsole = 3
$ExitWindow = 4
$WindowTaskName = $TaskName + '-window'

function Write-Step {
    param([string]$Message)
    Write-Output ('smoke: ' + $Message)
}

function Stop-Smoke {
    param([int]$Code, [string]$Message)
    Write-Output ('smoke: FAILED ' + $Message)
    exit $Code
}

# Native commands do not raise PowerShell errors, so their exit code has to be
# collected explicitly; the merged output is kept only to print on failure.
function Invoke-Native {
    param([string]$FileName, [string[]]$Arguments)
    $text = & $FileName @Arguments 2>&1 | Out-String
    [pscustomobject]@{ Exit = $LASTEXITCODE; Text = ('' + $text).Trim() }
}

# System.Diagnostics instead of Start-Process: the argument string is then
# exactly what this script builds, and the streams are read without temp files.
function Invoke-ConsoleExe {
    param([string]$Exe, [string[]]$Arguments = @(), [int]$TimeoutSeconds = 60)
    $startInfo = New-Object System.Diagnostics.ProcessStartInfo
    $startInfo.FileName = $Exe
    # Only simple arguments are passed here, so joining with spaces is enough.
    $startInfo.Arguments = ($Arguments -join ' ')
    $startInfo.WorkingDirectory = $Root
    $startInfo.UseShellExecute = $false
    $startInfo.RedirectStandardOutput = $true
    $startInfo.RedirectStandardError = $true
    $startInfo.StandardOutputEncoding = [System.Text.Encoding]::UTF8
    $startInfo.StandardErrorEncoding = [System.Text.Encoding]::UTF8
    $process = [System.Diagnostics.Process]::Start($startInfo)
    try {
        # Reading before waiting keeps a chatty child from blocking on a full pipe.
        $outRead = $process.StandardOutput.ReadToEndAsync()
        $errRead = $process.StandardError.ReadToEndAsync()
        if (-not $process.WaitForExit($TimeoutSeconds * 1000)) {
            Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
            Stop-Smoke $ExitCli ('timed out after ' + $TimeoutSeconds + 's: ' + $Exe)
        }
        [pscustomobject]@{
            Exit = $process.ExitCode
            Out  = [string]$outRead.Result
            Err  = [string]$errRead.Result
        }
    }
    finally {
        $process.Dispose()
    }
}

function Get-ChewvyApp {
    Get-Process -Name 'chewvy' -ErrorAction SilentlyContinue | Select-Object -First 1
}

# The Subsystem field of a PE image: 2 is a GUI program (no console), 3 a
# console program. It sits 68 bytes into the optional header in both PE32 and
# PE32+, and the optional header follows the 4-byte signature and the 20-byte
# file header.
function Get-PeSubsystem {
    param([string]$Path)
    $stream = [System.IO.File]::OpenRead($Path)
    try {
        $buffer = New-Object byte[] 4096
        $read = $stream.Read($buffer, 0, $buffer.Length)
    }
    finally {
        $stream.Dispose()
    }
    if ($read -lt 64) { return $null }
    $peOffset = [BitConverter]::ToInt32($buffer, 0x3C)
    $field = $peOffset + 24 + 68
    if ($peOffset -lt 0 -or ($field + 2) -gt $read) { return $null }
    if ([BitConverter]::ToUInt32($buffer, $peOffset) -ne 0x00004550) { return $null }
    [int][BitConverter]::ToUInt16($buffer, $field)
}

# %LOCALAPPDATA%\chewvy\logs of the account the task runs as, which is not
# necessarily the account running this script.
function Resolve-ChewvyLogDir {
    if ($LogDir) { return $LogDir }
    if ($RunAs -ieq $env:USERNAME) { return (Join-Path $env:LOCALAPPDATA 'chewvy\logs') }
    try {
        $account = New-Object System.Security.Principal.NTAccount($RunAs)
        $sid = $account.Translate([System.Security.Principal.SecurityIdentifier]).Value
        $key = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\' + $sid
        $profileDir = (Get-ItemProperty -LiteralPath $key).ProfileImagePath
        return (Join-Path $profileDir 'AppData\Local\chewvy\logs')
    }
    catch {
        Write-Step ('cannot find the profile of ' + $RunAs + ' (' + $_.Exception.Message +
            '); looking in this account''s LOCALAPPDATA - pass -LogDir if that is wrong')
        return (Join-Path $env:LOCALAPPDATA 'chewvy\logs')
    }
}

function Get-CrashReports {
    param([string]$Dir)
    @(Get-ChildItem -LiteralPath $Dir -Filter 'crash-*.txt' -File -ErrorAction SilentlyContinue |
        ForEach-Object { $_.Name })
}

# Runs inside the interactive session, where chewvy's window handle is usable.
# It reports through smoke-window.json next to itself; any failure is written
# there too, so the caller never has to guess.
$WindowHelper = @'
param([int]$MinimizedSeconds = 3, [int]$CloseSeconds = 15)
$ErrorActionPreference = 'Stop'
$result = [ordered]@{ ok = $false; error = ''; steps = @(); minimized_cpu_percent = $null; exit_code = $null }
$outFile = Join-Path $PSScriptRoot 'smoke-window.json'
try {
    Add-Type -Namespace ChewvySmoke -Name Win32 -MemberDefinition @"
[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
[DllImport("user32.dll")] public static extern bool IsIconic(IntPtr hWnd);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
[DllImport("user32.dll")] public static extern bool IsHungAppWindow(IntPtr hWnd);
"@
    $p = Get-Process -Name 'chewvy' -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $p) { throw 'no chewvy process in the interactive session' }
    # Holding the handle keeps ExitCode readable after the process ends.
    $null = $p.Handle
    $hwnd = $p.MainWindowHandle
    if ($hwnd -eq [IntPtr]::Zero) { throw 'chewvy has no top-level window in this session' }

    $null = [ChewvySmoke.Win32]::ShowWindow($hwnd, 6) # SW_MINIMIZE
    $cpuBefore = $p.TotalProcessorTime
    Start-Sleep -Seconds $MinimizedSeconds
    $p.Refresh()
    if ($p.HasExited) { throw ('chewvy exited while minimised, code ' + $p.ExitCode) }
    if (-not [ChewvySmoke.Win32]::IsIconic($hwnd)) { throw 'the window did not minimise' }
    $cpu = ($p.TotalProcessorTime - $cpuBefore).TotalMilliseconds / ($MinimizedSeconds * 10.0)
    $result.minimized_cpu_percent = [math]::Round($cpu, 1)
    $result.steps += 'minimised'

    $null = [ChewvySmoke.Win32]::ShowWindow($hwnd, 9) # SW_RESTORE
    Start-Sleep -Seconds 2
    $p.Refresh()
    if ($p.HasExited) { throw ('chewvy exited on restore, code ' + $p.ExitCode) }
    if ([ChewvySmoke.Win32]::IsIconic($hwnd)) { throw 'the window did not restore' }
    if (-not [ChewvySmoke.Win32]::IsWindowVisible($hwnd)) { throw 'the restored window is not visible' }
    if ([ChewvySmoke.Win32]::IsHungAppWindow($hwnd)) { throw 'the restored window is not responding' }
    $result.steps += 'restored'

    if (-not $p.CloseMainWindow()) { throw 'the close request could not be sent to the window' }
    if (-not $p.WaitForExit($CloseSeconds * 1000)) {
        throw ('chewvy was still running ' + $CloseSeconds + 's after its window was closed')
    }
    $result.exit_code = $p.ExitCode
    $result.steps += 'closed'
    if ($p.ExitCode -ne 0) { throw ('chewvy exited with code ' + $p.ExitCode + ' after a close') }
    $result.ok = $true
}
catch {
    $result.error = $_.Exception.Message
}
finally {
    $result | ConvertTo-Json | Set-Content -LiteralPath $outFile -Encoding UTF8
}
'@

if (-not $Root) { $Root = $PSScriptRoot }
$appExe = Join-Path $Root 'chewvy.exe'
$cliExe = Join-Path $Root 'chewvy-cli.exe'
foreach ($needed in @($cliExe, $appExe, (Join-Path $Root 'libmpv-2.dll'))) {
    if (-not (Test-Path -LiteralPath $needed)) {
        Stop-Smoke $ExitCli ('no ' + $needed + ' - unpack the zip and run smoke.ps1 from that directory')
    }
}

Write-Output ('smoke: PowerShell ' + $PSVersionTable.PSVersion + ' root=' + $Root)
$logDirResolved = Resolve-ChewvyLogDir
$logFile = Join-Path $logDirResolved 'chewvy.log'
$windowScript = Join-Path $Root 'smoke-window.ps1'
$windowResult = Join-Path $Root 'smoke-window.json'

# A chewvy left over from an earlier run would make "still alive" meaningless.
$leftover = Get-ChewvyApp
if ($leftover) {
    Write-Step ('ending leftover chewvy pid ' + $leftover.Id)
    Stop-Process -Id $leftover.Id -Force -ErrorAction SilentlyContinue
    Start-Sleep -Seconds 1
}

try {
    $noArgs = Invoke-ConsoleExe -Exe $cliExe -Arguments @()
    if ($noArgs.Exit -ne 2) {
        Stop-Smoke $ExitCli ('chewvy-cli without arguments exited ' + $noArgs.Exit +
            ', expected 2 (usage). stderr: ' + $noArgs.Err.Trim())
    }
    Write-Step 'chewvy-cli without arguments exits 2 (usage), so every DLL it imports resolved'

    $version = Invoke-ConsoleExe -Exe $cliExe -Arguments @('--version')
    if ($version.Exit -ne 0) {
        Stop-Smoke $ExitCli ('chewvy-cli --version exited ' + $version.Exit +
            '. stderr: ' + $version.Err.Trim())
    }
    Write-Step ('chewvy-cli --version ok: ' + $version.Out.Trim())

    $status = Invoke-ConsoleExe -Exe $cliExe -Arguments @('status')
    if ($status.Exit -ne 0) {
        Stop-Smoke $ExitCli ('chewvy-cli status exited ' + $status.Exit +
            '. stderr: ' + $status.Err.Trim())
    }
    try {
        $report = $status.Out | ConvertFrom-Json
    }
    catch {
        Stop-Smoke $ExitCli ('chewvy-cli status did not print JSON: ' + $_.Exception.Message)
    }
    if ($report.tool -ne 'chewvy-cli') {
        Stop-Smoke $ExitCli ('unexpected status report: ' + $status.Out.Trim())
    }
    Write-Step ('chewvy-cli status ok without an account or network; native_missing=' +
        ($report.native_missing -join ','))

    # A console-subsystem chewvy.exe would get a console window from Windows
    # whenever it is started from Explorer or the Start menu.
    $subsystem = Get-PeSubsystem -Path $appExe
    if ($subsystem -ne 2) {
        Stop-Smoke $ExitLogConsole ('chewvy.exe has PE subsystem ' + $subsystem +
            ', expected 2 (Windows GUI): starting it would open a console window')
    }
    Write-Step 'chewvy.exe is a GUI-subsystem program, so it opens no console window'

    $crashesBefore = Get-CrashReports -Dir $logDirResolved

    # An interactive-only task is the only way to reach the console session from
    # a non-interactive SSH connection, and a "once" schedule needs a start time.
    $taskExe = $appExe
    if ($SoftwareGL) {
        foreach ($dll in @('opengl32.dll', 'libgallium_wgl.dll')) {
            if (-not (Test-Path -LiteralPath (Join-Path $Root $dll))) {
                Stop-Smoke $ExitGui ('-SoftwareGL needs Mesa ' + $dll + ' in ' + $Root)
            }
        }
        # The task cannot carry environment variables, so a wrapper sets one.
        $taskExe = Join-Path $Root 'run-llvmpipe.cmd'
        $wrapper = @('@echo off', 'set GALLIUM_DRIVER=llvmpipe', ('cd /d "' + $Root + '"'), ('"' + $appExe + '"'))
        Set-Content -LiteralPath $taskExe -Value $wrapper -Encoding ASCII
        Write-Step 'software OpenGL: Mesa llvmpipe via run-llvmpipe.cmd'
    }
    $startAt = (Get-Date).AddMinutes(1)
    $startTime = '{0:D2}:{1:D2}' -f $startAt.Hour, $startAt.Minute
    $created = Invoke-Native -FileName 'schtasks' -Arguments @(
        '/create', '/tn', $TaskName, '/tr', $taskExe,
        '/sc', 'once', '/st', $startTime, '/it', '/ru', $RunAs, '/f')
    if ($created.Exit -ne 0) {
        Stop-Smoke $ExitGui ('schtasks /create failed with ' + $created.Exit +
            ': ' + $created.Text)
    }
    Write-Step ('created interactive-only task ' + $TaskName + ' as ' + $RunAs +
        ' for ' + $startTime)

    # NTFS keeps timestamps to 100 ns, but leave a little slack for clocks.
    $startedUtc = (Get-Date).ToUniversalTime().AddSeconds(-2)
    $ran = Invoke-Native -FileName 'schtasks' -Arguments @('/run', '/tn', $TaskName)
    if ($ran.Exit -ne 0) {
        Stop-Smoke $ExitGui ('schtasks /run failed with ' + $ran.Exit + ': ' + $ran.Text)
    }

    $process = $null
    foreach ($second in 1..$StartSeconds) {
        Start-Sleep -Seconds 1
        $process = Get-ChewvyApp
        if ($process) { break }
    }
    if (-not $process) {
        $state = Invoke-Native -FileName 'schtasks' -Arguments @(
            '/query', '/tn', $TaskName, '/v', '/fo', 'LIST')
        Stop-Smoke $ExitGui ('chewvy did not appear within ' + $StartSeconds +
            's of the task starting. Task state:' +
            [Environment]::NewLine + $state.Text)
    }
    Write-Step ('chewvy started as pid ' + $process.Id + ', watching it for ' +
        $AliveSeconds + 's')

    Start-Sleep -Seconds $AliveSeconds
    $alive = Get-Process -Id $process.Id -ErrorAction SilentlyContinue
    if (-not $alive) {
        Stop-Smoke $ExitGui ('chewvy exited within ' + $AliveSeconds +
            's of starting in the interactive session')
    }
    # Cross-session window handles are best effort: report them, do not fail on them.
    $windowState = if ($alive.MainWindowHandle -ne 0) { 'has a top-level window' } else { 'no window handle seen' }
    Write-Step ('chewvy still alive after ' + $AliveSeconds + 's and ' + $windowState)

    # A console program started without one gets a conhost.exe as its child; a
    # GUI program never does.
    $consoleHosts = @(Get-CimInstance -ClassName Win32_Process -Filter ('ParentProcessId = ' + $process.Id) |
        Where-Object { $_.Name -ieq 'conhost.exe' })
    if ($consoleHosts.Count -gt 0) {
        Stop-Smoke $ExitLogConsole ('chewvy has a console host (conhost.exe pid ' +
            $consoleHosts[0].ProcessId + '), so a console window was created')
    }
    Write-Step 'no console host is attached to chewvy'

    # The log is opened at start (the previous run's is moved to chewvy.1.log),
    # so a fresh chewvy.log must be there by now; allow a few seconds anyway.
    $logItem = $null
    foreach ($second in 1..10) {
        $logItem = Get-Item -LiteralPath $logFile -ErrorAction SilentlyContinue
        if ($logItem -and $logItem.LastWriteTimeUtc -ge $startedUtc) { break }
        $logItem = $null
        Start-Sleep -Seconds 1
    }
    if (-not $logItem) {
        Stop-Smoke $ExitLogConsole ('no chewvy.log written since the start in ' + $logDirResolved +
            ' (pass -LogDir if the RunAs account keeps it elsewhere)')
    }
    Write-Step ('chewvy.log written: ' + $logFile + ' (' + $logItem.Length + ' bytes so far)')

    if ($SkipWindowChecks) {
        Write-Step 'minimise/restore/close skipped (-SkipWindowChecks)'
    }
    else {
        Set-Content -LiteralPath $windowScript -Value $WindowHelper -Encoding UTF8
        Remove-Item -LiteralPath $windowResult -Force -ErrorAction SilentlyContinue
        $helperCommand = 'powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File "' +
            $windowScript + '" -MinimizedSeconds ' + $MinimizedSeconds + ' -CloseSeconds ' + $CloseSeconds
        # schtasks refuses a /tr longer than 261 characters.
        if ($helperCommand.Length -gt 261) {
            Stop-Smoke $ExitWindow ('the window-check command is ' + $helperCommand.Length +
                ' characters, more than schtasks accepts: run from a shorter -Root path, or pass -SkipWindowChecks')
        }
        $helperAt = (Get-Date).AddMinutes(1)
        $created = Invoke-Native -FileName 'schtasks' -Arguments @(
            '/create', '/tn', $WindowTaskName, '/tr', $helperCommand,
            '/sc', 'once', '/st', ('{0:D2}:{1:D2}' -f $helperAt.Hour, $helperAt.Minute),
            '/it', '/ru', $RunAs, '/f')
        if ($created.Exit -ne 0) {
            Stop-Smoke $ExitWindow ('schtasks /create for the window checks failed with ' +
                $created.Exit + ': ' + $created.Text)
        }
        $ran = Invoke-Native -FileName 'schtasks' -Arguments @('/run', '/tn', $WindowTaskName)
        if ($ran.Exit -ne 0) {
            Stop-Smoke $ExitWindow ('schtasks /run for the window checks failed with ' +
                $ran.Exit + ': ' + $ran.Text)
        }
        Write-Step ('minimising for ' + $MinimizedSeconds + 's, restoring, then closing the window')
        # PowerShell's own start-up and Add-Type's compile take a few seconds.
        $deadline = (Get-Date).AddSeconds($MinimizedSeconds + $CloseSeconds + 60)
        while (-not (Test-Path -LiteralPath $windowResult) -and (Get-Date) -lt $deadline) {
            Start-Sleep -Seconds 1
        }
        if (-not (Test-Path -LiteralPath $windowResult)) {
            Stop-Smoke $ExitWindow ('the window checks reported nothing in ' + $windowResult)
        }
        # The helper may still be writing the file when it first appears.
        Start-Sleep -Milliseconds 500
        $window = Get-Content -LiteralPath $windowResult -Raw | ConvertFrom-Json
        Write-Step ('window steps done: ' + (@($window.steps) -join ', ') +
            '; CPU while minimised: ' + $window.minimized_cpu_percent + '% of one core')
        if (-not $window.ok) {
            Stop-Smoke $ExitWindow ('window check: ' + $window.error)
        }
        $newCrashes = @(Get-CrashReports -Dir $logDirResolved | Where-Object { $crashesBefore -notcontains $_ })
        if ($newCrashes.Count -gt 0) {
            Stop-Smoke $ExitWindow ('chewvy left a crash report: ' + ($newCrashes -join ', '))
        }
        Write-Step 'chewvy closed with exit code 0 and left no crash report'
    }
    Write-Output 'smoke: OK - chewvy-cli runs offline, chewvy starts in the console session without a console window and writes its log'
    exit 0
}
finally {
    $running = Get-ChewvyApp
    if ($running) {
        Stop-Process -Id $running.Id -Force -ErrorAction SilentlyContinue
        Write-Step ('ended chewvy pid ' + $running.Id)
    }
    $deleted = Invoke-Native -FileName 'schtasks' -Arguments @('/delete', '/tn', $TaskName, '/f')
    Write-Step ('deleted task ' + $TaskName + ' (schtasks /delete exited ' + $deleted.Exit + ')')
    if (-not $SkipWindowChecks) {
        $null = Invoke-Native -FileName 'schtasks' -Arguments @('/delete', '/tn', $WindowTaskName, '/f')
        Remove-Item -LiteralPath $windowScript, $windowResult -Force -ErrorAction SilentlyContinue
    }
}
