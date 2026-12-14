# a real claude (haiku) in a held pane survives an app restart and keeps the conversation.
# claude runs from a renamed copy so the restore test filter (which skips claude panes to protect the human's
# conversations) does not drop the pane. Keeps the real USERPROFILE for claude's login; kasaterm state is isolated.
param([string]$AppDir)
. (Join-Path $PSScriptRoot "common.ps1")
$rig = New-Rig "claude" $AppDir
Set-Content -LiteralPath (Join-Path $rig.Scratch "settings.json") -Value '{"shim_inject": false}' -Encoding ascii
$cc = Join-Path $rig.Scratch "cc-rig.exe"
Copy-Item "$env:USERPROFILE\.local\bin\claude.exe" $cc
$nonce = "KIWI-" + [guid]::NewGuid().ToString("N").Substring(0, 6).ToUpper()
try {
    $a1 = Start-RigApp $rig "first" 150 $false $null
    $s = Get-Surface $rig
    Send-Line $rig $s "echo base=%ANTHROPIC_BASE_URL%"
    Start-Sleep -Seconds 2
    $screen = Get-Screen $rig $s
    $base = [regex]::Match($screen, 'base=(http://127\.0\.0\.1:\d+/p/\S+)').Groups[1].Value
    $port = (Read-Shared $rig.PortFile).Trim()
    Check "held pane API base is the holder relay, not the app port" ($base -and $base -notlike "*:$port/*") "base $base app $port"
    Send-Line $rig $s "`"$cc`" --model haiku"
    $up = Wait-Until 90 {
        $t = Get-Screen $rig $s
        if ($t -match 'trust') { Invoke-Cli $rig @("tell", "--key", $s, "enter") | Out-Null; Start-Sleep -Seconds 2 }
        $t -match '\? for shortcuts|bypass permissions|shortcuts'
    }
    Check "claude came up in the held pane" $up ((Get-Screen $rig $s) -split "`n" | Select-Object -Last 3 | Out-String)
    Send-Line $rig $s "Remember this code word: $nonce. Reply with exactly the single word: noted"
    $noted = Wait-Until 120 { (Get-Screen $rig $s) -match '(?im)^\W*noted' }
    Check "claude answered through the relay" $noted "first question"
    $claude = Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -eq $cc } | Select-Object -First 1
    Check "claude process found" ([bool]$claude) "pid $($claude.ProcessId)"
    $gw1 = (Get-ChildItem -LiteralPath $rig.Scratch -Recurse -Filter "gateway.log" -ErrorAction SilentlyContinue | Select-Object -First 1)
    Note "gateway.log after first answer: $(if ($gw1) { (Get-Content $gw1.FullName | Measure-Object).Count } else { 'none' }) lines"
    $exited = $a1.WaitForExit(200 * 1000)
    Check "first app quits normally" ($exited -and $a1.ExitCode -eq 0) "exit $($a1.ExitCode)"
    Start-Sleep -Seconds 3
    Check "claude outlives the app" ([bool](Get-Process -Id $claude.ProcessId -ErrorAction SilentlyContinue)) "pid $($claude.ProcessId)"
    $a2 = Start-RigApp $rig "second" 150 $true $null
    $s2 = Get-Surface $rig
    Check "same pane number" ($s2 -eq $s) "$s -> $s2"
    $back = Wait-Until 30 { (Get-Screen $rig $s2) -match 'noted' }
    Check "reattached pane shows claude's screen" $back ""
    Send-Line $rig $s2 "What was the code word? Reply with only the code word."
    $kept = Wait-Until 120 { ((Get-Screen $rig $s2) -split "`n" | Where-Object { $_ -match [regex]::Escape($nonce) -and $_ -notmatch 'code word' }).Count -gt 0 }
    Check "same claude remembers after the restart" $kept $nonce
    $same = Get-CimInstance Win32_Process -Filter "ProcessId=$($claude.ProcessId)" -ErrorAction SilentlyContinue
    Check "still the same claude process" ($same -and $same.ExecutablePath -eq $cc) "pid $($claude.ProcessId)"
    $gw = Get-ChildItem -LiteralPath $rig.Scratch -Recurse -Filter "gateway.log" -ErrorAction SilentlyContinue | Select-Object -First 1
    $lines = if ($gw) { @(Get-Content $gw.FullName) } else { @() }
    Note "gateway.log lines total: $($lines.Count)"
    $lines | Select-Object -Last 4 | ForEach-Object { Note "gw: $_" }
    Send-Line $rig $s2 "/exit"
    Start-Sleep -Seconds 3
    $exited = $a2.WaitForExit(200 * 1000)
    Check "second app quits normally" ($exited -and $a2.ExitCode -eq 0) "exit $($a2.ExitCode)"
} finally {
    Show-Logs $rig
    Stop-Rig $rig
    Write-Host "`n== claude restart rig: $($rig.Scratch)"
    $script:results | ForEach-Object { Write-Host $_ }
}
