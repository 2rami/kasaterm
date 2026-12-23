# kasaterm — PTY 쥐는 프로세스 재시작 smoke(Windows, docs/pty-holder.md 「Windows」).
# 격리 앱을 쥐는 프로세스 실험으로 띄워 칸 셸에 표식을 남긴 뒤 앱을 정상 종료시키고, 그 셸과 쥐는 프로세스가 사는지,
# 다시 띄운 앱이 같은 셸(pid)에 다시 붙는지, 옛 셸의 kasaterm-cli 가 새 앱에 닿는지, 쥐는 프로세스를 죽이면 같은 칸에
# 새 셸이 서는지 본다. 격리 키는 smoke.ps1 과 같다. 거둘 때는 이번에 띄운 앱과, 명령줄에 --pty-holder 와 이 리그
# 폴더를 함께 가진 쥐는 프로세스만 끈다. 리그 폴더는 지우지 않는다(로그를 본다).
#
#   scripts\windows\holder-restart.ps1                 # target\release 의 kasaterm.exe·kasaterm-cli.exe
#   scripts\windows\holder-restart.ps1 -LostSuccessor  # 앱이 꺼진 사이 새 버전이 자리를 잇고 죽어 이전 버전만 남은 경우

[CmdletBinding()]
param(
    [string]$Repo = (Resolve-Path "$PSScriptRoot\..\.."),
    [string]$AppDirectory,
    [ValidateRange(20, 300)][int]$FirstRunSeconds = 45,
    [ValidateRange(30, 300)][int]$SecondRunSeconds = 120,
    [switch]$LostSuccessor
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$repoRoot = (Resolve-Path -LiteralPath $Repo).Path
if (-not $AppDirectory) { $AppDirectory = Join-Path $repoRoot "target\release" }
$appDir = (Resolve-Path -LiteralPath $AppDirectory).Path
$appExe = Join-Path $appDir "kasaterm.exe"
$cliExe = Join-Path $appDir "kasaterm-cli.exe"
foreach ($binary in @($appExe, $cliExe)) {
    if (-not (Test-Path -LiteralPath $binary)) { throw "missing $binary" }
}

$nonce = [guid]::NewGuid().ToString("N").Substring(0, 12)
$tempBase = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { [IO.Path]::GetTempPath() }
$scratch = Join-Path $tempBase "kt-holder-restart-$nonce"
foreach ($dir in @("home", "appdata", "localappdata", "tmp", "students", "collab")) {
    New-Item -ItemType Directory -Path (Join-Path $scratch $dir) -Force | Out-Null
}
# 소켓 이름은 named pipe 이름이 된다(마지막 조각) — 실행마다 달라야 남의 파이프를 안 문다.
$socketPath = Join-Path $scratch "kh-$nonce.sock"
$portFile = [IO.Path]::ChangeExtension($socketPath, ".mcp_port")
$pidFile = Join-Path $scratch "pty-holder.pid"
$cliErr = Join-Path $scratch "cli-stderr.txt"
$results = New-Object System.Collections.Generic.List[string]

function Check {
    param([string]$Name, [bool]$Ok, [string]$Detail)
    $mark = if ($Ok) { "PASS" } else { "FAIL" }
    $results.Add("[$mark] $Name — $Detail")
    Write-Host "[$mark] $Name — $Detail"
    if (-not $Ok) { throw "holder restart check failed: $Name — $Detail" }
}

function Read-Shared {
    param([string]$Path)
    if (-not (Test-Path -LiteralPath $Path)) { return "" }
    $share = [IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete
    $stream = [IO.File]::Open($Path, [IO.FileMode]::Open, [IO.FileAccess]::Read, $share)
    try { return (New-Object IO.StreamReader($stream, [Text.Encoding]::UTF8)).ReadToEnd() } finally { $stream.Dispose() }
}

function Wait-Until {
    param([string]$What, [int]$Seconds, [scriptblock]$Condition)
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        try { if (& $Condition) { return $true } } catch { }
        Start-Sleep -Milliseconds 500
    }
    return $false
}

function Invoke-Cli {
    param([string[]]$Arguments)
    $previous = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        $stdout = & $cliExe @Arguments 2> $cliErr
        $code = $LASTEXITCODE
    } finally { $ErrorActionPreference = $previous }
    if ($code -ne 0) { throw "kasaterm-cli $($Arguments -join ' ') exit $code`n$(Read-Shared $cliErr)" }
    return (($stdout | ForEach-Object { "$_" }) -join "`n")
}

function Get-Screen {
    param([string]$Surface)
    $text = [string]((Invoke-Cli -Arguments @("peek", $Surface)) | ConvertFrom-Json).result.text
    return ($text -replace "\r?\n", "")
}

function Get-FirstSurface {
    $script:surface = $null
    $found = Wait-Until -What "first pane" -Seconds 60 -Condition {
        $result = ((Invoke-Cli -Arguments @("identify")) | ConvertFrom-Json).result
        $id = if ($result.surface -is [string]) { $result.surface } else { $result.surface.id }
        if ($id) { $script:surface = [string]$id; $true } else { $false }
    }
    if (-not $found) { throw "no pane over $socketPath" }
    return $script:surface
}

# 칸 셸에서 powershell 을 띄워 그 부모(= 칸의 셸) pid 를 파일에 적게 한다. 친 줄엔 base64 뿐이라 파일 내용은 셸이
# 실제로 실행한 결과다.
function Get-ShellPid {
    param([string]$Surface)
    $marker = Join-Path $scratch ("pid-" + [guid]::NewGuid().ToString("N").Substring(0, 8) + ".txt")
    $payload = @'
$self = Get-CimInstance Win32_Process -Filter "ProcessId=$PID"
[IO.File]::WriteAllText('__MARKER__', [string]$self.ParentProcessId)
'@
    $payload = $payload.Replace("__MARKER__", $marker.Replace("'", "''"))
    $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($payload))
    # 다시 붙은 칸은 셸이 준비됐다고 보기 전에는 tell 을 거절한다(복원 직후) — 받을 때까지 다시 친다.
    $script:lastCliError = ""
    $sent = Wait-Until -What "tell" -Seconds 60 -Condition {
        try {
            Invoke-Cli -Arguments @("tell", "--raw", $Surface, "powershell.exe -NoLogo -NoProfile -NonInteractive -EncodedCommand $encoded") | Out-Null
            Invoke-Cli -Arguments @("tell", "--key", $Surface, "enter") | Out-Null
            $true
        } catch {
            $script:lastCliError = "$_"
            $false
        }
    }
    if (-not $sent) { throw "pane $Surface refused tell: $($script:lastCliError)" }
    $written = Wait-Until -What "shell pid" -Seconds 40 -Condition { (Read-Shared $marker).Trim() -match '^\d+$' }
    if (-not $written) { throw "pane $Surface did not run the payload`n$(Get-Screen $Surface)" }
    return [int](Read-Shared $marker).Trim()
}

function Get-HolderProcess {
    param([string]$HolderPid = (Read-Shared $pidFile).Trim())
    if (-not $HolderPid) { return $null }
    $process = Get-CimInstance Win32_Process -Filter "ProcessId=$HolderPid" -ErrorAction SilentlyContinue
    # 명령줄로 이 리그의 쥐는 프로세스인지 확인한다 — 같은 pid 가 다른 프로세스에 다시 쓰였을 수 있다.
    if ($process -and $process.CommandLine -like "*--pty-holder*" -and $process.CommandLine -like "*$scratch*") { return $process }
    return $null
}

function Start-App {
    param([string]$Label, [int]$Seconds, [bool]$Restore)
    $environment = [ordered]@{
        HOME = Join-Path $scratch "home"; USERPROFILE = Join-Path $scratch "home"
        APPDATA = Join-Path $scratch "appdata"; LOCALAPPDATA = Join-Path $scratch "localappdata"
        TEMP = Join-Path $scratch "tmp"; TMP = Join-Path $scratch "tmp"; TMPDIR = Join-Path $scratch "tmp"
        KASATERM_SESSION_FILE = Join-Path $scratch "session.json"
        KASATERM_SETTINGS_FILE = Join-Path $scratch "settings.json"
        KASATERM_WINDOW_FILE = Join-Path $scratch "window.json"
        KASATERM_DEVICE_FILE = Join-Path $scratch "device.json"
        KASATERM_STUDENTS_DIR = Join-Path $scratch "students"
        KASATERM_COLLAB_ROOT = Join-Path $scratch "collab"
        KASATERM_MOBILE_USERS = Join-Path $scratch "mobile-users.json"
        KASATERM_KASANET_KEY = Join-Path $scratch "kasanet.key"
        KASATERM_KASANET = "off"; KASATERM_MACHINES = "[]"
        KASATERM_SOCKET_PATH = $socketPath; CMUX_SOCKET_PATH = $socketPath
        KASATERM_AUTORESTORE = $(if ($Restore) { "restore" } else { "fresh" })
        KASATERM_SERVER_RESTORE_TEST = $(if ($Restore) { "1" } else { $null })
        KASATERM_AUTOQUIT_MS = "$($Seconds * 1000)"
        KASATERM_NO_FOCUS = "1"; KASATERM_WINDOW_SIZE = "1100,700"
        KASATERM_SHELL = "$env:SystemRoot\System32\cmd.exe"
        KASATERM_PTY_HOLDER = "1"
        KASATERM_PANE_ID = $null; KASATERM_TMUX_SHIM_DIR = $null; NO_COLOR = $null
    }
    $saved = @{}
    foreach ($key in $environment.Keys) {
        $saved[$key] = [Environment]::GetEnvironmentVariable($key, "Process")
        [Environment]::SetEnvironmentVariable($key, $environment[$key], "Process")
    }
    try {
        Remove-Item -LiteralPath $portFile -ErrorAction SilentlyContinue
        $proc = Start-Process -FilePath $appExe -WorkingDirectory $scratch -PassThru `
            -RedirectStandardOutput (Join-Path $scratch "$Label-stdout.log") -RedirectStandardError (Join-Path $scratch "$Label-stderr.log")
        $null = $proc.Handle
    } finally {
        foreach ($key in $saved.Keys) { [Environment]::SetEnvironmentVariable($key, $saved[$key], "Process") }
    }
    $stderr = Join-Path $scratch "$Label-stderr.log"
    $ready = Wait-Until -What "socket" -Seconds 90 -Condition {
        (Test-Path -LiteralPath $portFile) -and ((Read-Shared $stderr) -match '\[agent-socket\] listening on')
    }
    Check -Name "$Label boot" -Ok $ready -Detail "pid $($proc.Id)"
    return $proc
}

$apps = New-Object System.Collections.Generic.List[object]
[Environment]::SetEnvironmentVariable("KASATERM_SOCKET_PATH", $socketPath, "Process")
[Environment]::SetEnvironmentVariable("CMUX_SOCKET_PATH", $socketPath, "Process")
[Environment]::SetEnvironmentVariable("KASATERM_PANE_ID", $null, "Process")
try {
    $first = Start-App -Label "first" -Seconds $FirstRunSeconds -Restore $false
    $apps.Add($first)
    $surface = Get-FirstSurface
    $shell1 = Get-ShellPid $surface
    $holder = Get-HolderProcess
    Check -Name "holder runs from the per-build copy" -Ok ([bool]$holder -and $holder.ExecutablePath -like "$scratch\holder\*") `
        -Detail "$($holder.ProcessId) $($holder.ExecutablePath)"
    $mark = "held-$nonce"
    Invoke-Cli -Arguments @("tell", "--raw", $surface, "set KT_MARK=$mark") | Out-Null
    Invoke-Cli -Arguments @("tell", "--key", $surface, "enter") | Out-Null
    Start-Sleep -Seconds 6
    $exited = $first.WaitForExit(($FirstRunSeconds + 60) * 1000)
    Check -Name "first app quits normally" -Ok ($exited -and $first.ExitCode -eq 0) -Detail "exit $($first.ExitCode)"
    Start-Sleep -Seconds 2
    Check -Name "shell outlives the app" -Ok ([bool](Get-Process -Id $shell1 -ErrorAction SilentlyContinue)) -Detail "shell pid $shell1"
    Check -Name "holder outlives the app" -Ok ([bool](Get-Process -Id $holder.ProcessId -ErrorAction SilentlyContinue)) -Detail "holder pid $($holder.ProcessId)"

    if ($LostSuccessor) {
        $control = Join-Path $scratch "pty-holder.sock"
        $successor = Start-Process -FilePath $holder.ExecutablePath -ArgumentList "--pty-holder", "`"$control`"", "--take-over" -WindowStyle Hidden -PassThru
        $took = Wait-Until -What "take-over" -Seconds 30 -Condition { (Read-Shared $pidFile).Trim() -eq "$($successor.Id)" }
        Check -Name "a successor took the shared name" -Ok $took -Detail "holder $($holder.ProcessId) -> $($successor.Id)"
        Stop-Process -Id $successor.Id -Force
        $successor.WaitForExit()
        Check -Name "shell outlives the successor" -Ok ([bool](Get-Process -Id $shell1 -ErrorAction SilentlyContinue)) -Detail "shell pid $shell1"
    }

    $second = Start-App -Label "second" -Seconds $SecondRunSeconds -Restore $true
    $apps.Add($second)
    $surface2 = Get-FirstSurface
    Check -Name "restored pane keeps its number" -Ok ($surface2 -eq $surface) -Detail "$surface -> $surface2"
    $shell2 = Get-ShellPid $surface2
    Check -Name "reattached to the same shell" -Ok ($shell2 -eq $shell1) -Detail "$shell1 -> $shell2"
    Invoke-Cli -Arguments @("tell", "--raw", $surface2, "echo KT=%KT_MARK%") | Out-Null
    Invoke-Cli -Arguments @("tell", "--key", $surface2, "enter") | Out-Null
    $kept = Wait-Until -What "mark" -Seconds 30 -Condition { (Get-Screen $surface2).Contains("KT=$mark") }
    Check -Name "shell state survived" -Ok $kept -Detail "KT_MARK=$mark"
    $cliOut = Join-Path $scratch "old-shell-cli.txt"
    Invoke-Cli -Arguments @("tell", "--raw", $surface2, "kasaterm-cli identify > `"$cliOut`" 2>&1") | Out-Null
    Invoke-Cli -Arguments @("tell", "--key", $surface2, "enter") | Out-Null
    $reached = Wait-Until -What "old shell cli" -Seconds 30 -Condition { (Read-Shared $cliOut) -match '"ok"\s*:\s*true' }
    Check -Name "old shell's kasaterm-cli reaches the new app" -Ok $reached -Detail (Read-Shared $cliOut).Trim()

    if ($LostSuccessor) {
        $next = Get-HolderProcess
        Check -Name "a new holder stands for the one left behind" -Ok ([bool]$next -and $next.ProcessId -ne $holder.ProcessId) `
            -Detail "$($holder.ProcessId), now $($next.ProcessId)"
    } else {
        $holder = Get-HolderProcess
        Stop-Process -Id $holder.ProcessId -Force
        $revived = $null
        $back = Wait-Until -What "revived pane" -Seconds 60 -Condition {
            $script:revived = Get-ShellPid $surface2
            $script:revived -ne $shell1
        }
        Check -Name "killed holder: pane stands again with a new shell" -Ok $back -Detail "shell $shell1 -> $($script:revived)"
        $next = Get-HolderProcess
        Check -Name "a new holder took over" -Ok ([bool]$next -and $next.ProcessId -ne $holder.ProcessId) -Detail "$($holder.ProcessId) -> $($next.ProcessId)"
        Check -Name "app survived the holder's death" -Ok (-not $second.HasExited) -Detail "pid $($second.Id)"
    }
    $exited = $second.WaitForExit(($SecondRunSeconds + 60) * 1000)
    Check -Name "second app quits normally" -Ok ($exited -and $second.ExitCode -eq 0) -Detail "exit $($second.ExitCode)"
} finally {
    foreach ($app in $apps) { if (-not $app.HasExited) { Stop-Process -Id $app.Id -Force -ErrorAction SilentlyContinue } }
    $left = @(Get-HolderProcess) + $(if ($holder) { @(Get-HolderProcess -HolderPid $holder.ProcessId) })
    foreach ($process in $left) { if ($process) { Stop-Process -Id $process.ProcessId -Force -ErrorAction SilentlyContinue } }
    Write-Host "`n== holder restart smoke: $scratch"
    $results | ForEach-Object { Write-Host $_ }
    foreach ($log in @("first-stderr.log", "second-stderr.log")) {
        $path = Join-Path $scratch $log
        if (Test-Path -LiteralPath $path) {
            Write-Host "-- $log (pty-holder·restore lines)"
            Select-String -LiteralPath $path -Pattern 'pty-holder|restore|agent-socket|held' | ForEach-Object { $_.Line }
        }
    }
    $holderLog = Join-Path $scratch "pty-holder.log"
    if (Test-Path -LiteralPath $holderLog) { Write-Host "-- pty-holder.log"; Get-Content -LiteralPath $holderLog -Tail 60 }
    $cliTail = Read-Shared $cliErr
    if ($cliTail) { Write-Host "-- last kasaterm-cli stderr"; Write-Host $cliTail }
}
