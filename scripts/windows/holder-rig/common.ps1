# Shared helpers for the PTY holder rigs on the home PC. ASCII only (Windows PowerShell 5 reads BOM-less files as ANSI).
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
$script:results = New-Object System.Collections.Generic.List[string]

function Check([string]$Name, [bool]$Ok, [string]$Detail) {
    $mark = if ($Ok) { "PASS" } else { "FAIL" }
    $line = "[$mark] $Name - $Detail"
    $script:results.Add($line); Write-Host $line
    if ($script:resultFile) { Add-Content -LiteralPath $script:resultFile -Value $line }
    if (-not $Ok) { throw "check failed: $Name - $Detail" }
}

function Note([string]$Text) {
    $script:results.Add("[NOTE] $Text"); Write-Host "[NOTE] $Text"
    if ($script:resultFile) { Add-Content -LiteralPath $script:resultFile -Value "[NOTE] $Text" }
}

function Read-Shared([string]$Path) {
    if (-not (Test-Path -LiteralPath $Path)) { return "" }
    $share = [IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete
    $s = [IO.File]::Open($Path, [IO.FileMode]::Open, [IO.FileAccess]::Read, $share)
    try { return (New-Object IO.StreamReader($s, [Text.Encoding]::UTF8)).ReadToEnd() } finally { $s.Dispose() }
}

function Wait-Until([int]$Seconds, [scriptblock]$Condition) {
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        try { if (& $Condition) { return $true } } catch { }
        Start-Sleep -Milliseconds 500
    }
    return $false
}

function New-Rig([string]$Name, [string]$AppDir) {
    $id = [guid]::NewGuid().ToString("N").Substring(0, 10)
    $scratch = Join-Path $env:TEMP "kt-holder-rig\$Name-$id"
    foreach ($d in @("students", "collab", "tmp")) { New-Item -ItemType Directory -Force -Path (Join-Path $scratch $d) | Out-Null }
    $rig = [pscustomobject]@{
        Name = $Name; Scratch = $scratch; AppDir = $AppDir
        Exe = Join-Path $AppDir "kasaterm.exe"; Cli = Join-Path $AppDir "kasaterm-cli.exe"
        Socket = Join-Path $scratch "kr-$id.sock"; CliErr = Join-Path $scratch "cli-stderr.txt"
        Apps = New-Object System.Collections.Generic.List[object]
    }
    $script:resultFile = Join-Path $scratch "results.txt"
    $rig | Add-Member -NotePropertyName PortFile -NotePropertyValue ([IO.Path]::ChangeExtension($rig.Socket, ".mcp_port"))
    return $rig
}

function Start-RigApp($Rig, [string]$Label, [int]$Seconds, [bool]$Restore, [hashtable]$Extra) {
    $s = $Rig.Scratch
    $envs = [ordered]@{
        KASATERM_SESSION_FILE = Join-Path $s "session.json"; KASATERM_SETTINGS_FILE = Join-Path $s "settings.json"
        KASATERM_WINDOW_FILE = Join-Path $s "window.json"; KASATERM_DEVICE_FILE = Join-Path $s "device.json"
        KASATERM_STUDENTS_DIR = Join-Path $s "students"; KASATERM_COLLAB_ROOT = Join-Path $s "collab"
        KASATERM_MOBILE_USERS = Join-Path $s "mobile-users.json"; KASATERM_KASANET_KEY = Join-Path $s "kasanet.key"
        KASATERM_PET_DIR = Join-Path $s "pet"
        KASATERM_KASANET = "off"; KASATERM_MACHINES = "[]"
        KASATERM_SOCKET_PATH = $Rig.Socket; CMUX_SOCKET_PATH = $Rig.Socket
        KASATERM_BIND = "127.0.0.1"; KASATERM_HTTP_PORT = "0"
        KASATERM_AUTORESTORE = $(if ($Restore) { "restore" } else { "fresh" })
        KASATERM_SERVER_RESTORE_TEST = $(if ($Restore) { "1" } else { $null })
        KASATERM_AUTOQUIT_MS = "$($Seconds * 1000)"
        KASATERM_NO_FOCUS = "1"; KASATERM_WINDOW_SIZE = "1100,700"
        KASATERM_SHELL = "$env:SystemRoot\System32\cmd.exe"
        KASATERM_PTY_HOLDER = "1"
        KASATERM_PANE_ID = $null; KASATERM_TMUX_SHIM_DIR = $null; NO_COLOR = $null; CLAUDECODE = $null
    }
    if ($Extra) { foreach ($k in $Extra.Keys) { $envs[$k] = $Extra[$k] } }
    $saved = @{}
    foreach ($k in $envs.Keys) { $saved[$k] = [Environment]::GetEnvironmentVariable($k, "Process"); [Environment]::SetEnvironmentVariable($k, $envs[$k], "Process") }
    try {
        Remove-Item -LiteralPath $Rig.PortFile -ErrorAction SilentlyContinue
        $p = Start-Process -FilePath $Rig.Exe -WorkingDirectory $s -PassThru `
            -RedirectStandardOutput (Join-Path $s "$Label-stdout.log") -RedirectStandardError (Join-Path $s "$Label-stderr.log")
        $null = $p.Handle
    } finally { foreach ($k in $saved.Keys) { [Environment]::SetEnvironmentVariable($k, $saved[$k], "Process") } }
    $Rig.Apps.Add($p)
    $err = Join-Path $s "$Label-stderr.log"
    $ready = Wait-Until 90 { (Test-Path -LiteralPath $Rig.PortFile) -and ((Read-Shared $err) -match '\[agent-socket\] listening on') }
    if (-not $ready) { Write-Host (Read-Shared $err) }
    Check "$Label boot" $ready "pid $($p.Id)"
    $port = (Read-Shared $Rig.PortFile).Trim()
    Check "$Label HTTP off the human 8765" ($port -ne "8765") "port $port"
    return $p
}

function Invoke-Cli($Rig, [string[]]$CliArgs) {
    $prev = $ErrorActionPreference; $ErrorActionPreference = "Continue"
    $env:KASATERM_SOCKET_PATH = $Rig.Socket; $env:CMUX_SOCKET_PATH = $Rig.Socket; $env:KASATERM_PANE_ID = $null
    try { $out = & $Rig.Cli @CliArgs 2> $Rig.CliErr; $code = $LASTEXITCODE } finally { $ErrorActionPreference = $prev }
    if ($code -ne 0) { throw "kasaterm-cli $($CliArgs -join ' ') exit $code $(Read-Shared $Rig.CliErr)" }
    return (($out | ForEach-Object { "$_" }) -join "`n")
}

function Get-Screen($Rig, [string]$Surface) {
    return [string]((Invoke-Cli $Rig @("peek", $Surface)) | ConvertFrom-Json).result.text
}

function Get-Surface($Rig) {
    $script:surf = $null
    $ok = Wait-Until 60 {
        $r = ((Invoke-Cli $Rig @("identify")) | ConvertFrom-Json).result
        $id = if ($r.surface -is [string]) { $r.surface } else { $r.surface.id }
        if ($id) { $script:surf = [string]$id; $true } else { $false }
    }
    if (-not $ok) { throw "no pane" }
    return $script:surf
}

function Send-Line($Rig, [string]$Surface, [string]$Text) {
    $script:sendErr = ""
    $ok = Wait-Until 60 {
        try { Invoke-Cli $Rig @("tell", "--raw", $Surface, $Text) | Out-Null; Invoke-Cli $Rig @("tell", "--key", $Surface, "enter") | Out-Null; $true }
        catch { $script:sendErr = "$_"; $false }
    }
    if (-not $ok) { throw "tell refused: $($script:sendErr)" }
}

function Get-Holder($Rig) {
    $holderPid = (Read-Shared (Join-Path $Rig.Scratch "pty-holder.pid")).Trim()
    if (-not $holderPid) { return $null }
    $p = Get-CimInstance Win32_Process -Filter "ProcessId=$holderPid" -ErrorAction SilentlyContinue
    if ($p -and $p.CommandLine -like "*--pty-holder*" -and $p.CommandLine -like "*$($Rig.Scratch)*") { return $p }
    return $null
}

function Stop-Rig($Rig) {
    foreach ($a in $Rig.Apps) { if (-not $a.HasExited) { Stop-Process -Id $a.Id -Force -ErrorAction SilentlyContinue } }
    for ($i = 0; $i -lt 5; $i++) {
        $h = Get-Holder $Rig
        if (-not $h) { break }
        Stop-Process -Id $h.ProcessId -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 500
    }
    # Anything else still running from this rig folder (shells, OpenConsole, test helpers).
    Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -like "*$($Rig.Scratch)*" -or $_.ExecutablePath -like "$($Rig.Scratch)*" } |
        ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
}

function Show-Logs($Rig) {
    foreach ($f in (Get-ChildItem -LiteralPath $Rig.Scratch -Filter "*-stderr.log")) {
        Write-Host "-- $($f.Name)"
        Select-String -LiteralPath $f.FullName -Pattern 'pty-holder|restore|held|agent-socket|gpu\]|kasaspace-mcp|panic|error' | ForEach-Object { $_.Line } | Select-Object -Last 40
    }
    $h = Join-Path $Rig.Scratch "pty-holder.log"
    if (Test-Path $h) { Write-Host "-- pty-holder.log"; Get-Content $h -Tail 40 }
}
