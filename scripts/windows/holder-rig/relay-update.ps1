# the holder's API relay keeps a streaming response alive across an app restart, holds a request made while
# the app is down, and nothing the held pane keeps running locks the install folder (what MSI replaces).
param([string]$AppDir)
. (Join-Path $PSScriptRoot "common.ps1")
$rig = New-Rig "relay" $AppDir
# A copy of the app laid out like the install folder; the rig runs from it so we can ask who holds its files.
$install = Join-Path $rig.Scratch "install\bin"
New-Item -ItemType Directory -Force -Path (Join-Path $install "conpty") | Out-Null
Copy-Item (Join-Path $AppDir "kasaterm.exe"), (Join-Path $AppDir "kasaterm-cli.exe") $install
foreach ($c in @((Join-Path $AppDir "conpty"), "$env:ProgramFiles\kasaterm\bin\conpty")) {
    if (Test-Path (Join-Path $c "conpty.dll")) { Copy-Item "$c\*" (Join-Path $install "conpty"); break }
}
$rig.Exe = Join-Path $install "kasaterm.exe"; $rig.Cli = Join-Path $install "kasaterm-cli.exe"
$portFile = Join-Path $rig.Scratch "upstream.port"; $upLog = Join-Path $rig.Scratch "upstream.log"
$py = (Get-Command python).Source
$up = Start-Process -FilePath $py -ArgumentList @("-I", (Join-Path $PSScriptRoot "fake_upstream.py"), $portFile, $upLog) -PassThru -WindowStyle Hidden
$rig.Apps.Add($up)
$null = Wait-Until 20 { Test-Path $portFile }
$upstream = "http://127.0.0.1:$((Read-Shared $portFile).Trim())"
$extra = @{ KASATERM_PROXY_UPSTREAM = $upstream }

Add-Type -TypeDefinition @"
using System; using System.Runtime.InteropServices; using System.Collections.Generic;
public static class Rm {
  [StructLayout(LayoutKind.Sequential)] struct UNIQUE { public int pid; public System.Runtime.InteropServices.ComTypes.FILETIME start; }
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)] struct INFO { public UNIQUE p; [MarshalAs(UnmanagedType.ByValTStr, SizeConst=256)] public string app; [MarshalAs(UnmanagedType.ByValTStr, SizeConst=64)] public string svc; public int type; public int status; public int session; public bool restartable; }
  [DllImport("rstrtmgr.dll", CharSet=CharSet.Unicode)] static extern int RmStartSession(out uint h, int f, System.Text.StringBuilder k);
  [DllImport("rstrtmgr.dll")] static extern int RmEndSession(uint h);
  [DllImport("rstrtmgr.dll", CharSet=CharSet.Unicode)] static extern int RmRegisterResources(uint h, uint n, string[] files, uint a, IntPtr b, uint c, string[] d);
  [DllImport("rstrtmgr.dll")] static extern int RmGetList(uint h, out uint need, ref uint n, [In, Out] INFO[] infos, ref uint reasons);
  public static string[] Users(string[] files) {
    uint h; var key = new System.Text.StringBuilder(64);
    if (RmStartSession(out h, 0, key) != 0) throw new Exception("RmStartSession");
    try {
      if (RmRegisterResources(h, (uint)files.Length, files, 0, IntPtr.Zero, 0, null) != 0) throw new Exception("RmRegisterResources");
      uint need = 0, n = 0, reasons = 0;
      int r = RmGetList(h, out need, ref n, null, ref reasons);
      if (r == 0) return new string[0];
      var infos = new INFO[need]; n = need;
      r = RmGetList(h, out need, ref n, infos, ref reasons);
      if (r != 0) throw new Exception("RmGetList " + r);
      var list = new List<string>();
      for (int i = 0; i < n; i++) list.Add(infos[i].p.pid + " " + infos[i].app);
      return list.ToArray();
    } finally { RmEndSession(h); }
  }
}
"@
$installFiles = @(Get-ChildItem -LiteralPath $install -Recurse -File | ForEach-Object FullName)

try {
    $a1 = Start-RigApp $rig "first" 40 $false $extra
    $s = Get-Surface $rig
    $users = [Rm]::Users($installFiles)
    Note "Restart Manager with the app up: $($users -join '; ')"
    $c1 = Join-Path $rig.Scratch "client-live.log"; $c2 = Join-Path $rig.Scratch "client-down.log"
    $client = Join-Path $PSScriptRoot "stream_client.py"
    $wait = [int]((40 - 1) - ((Get-Date) - $a1.StartTime).TotalSeconds)
    # One stream that is mid-flight when the app quits, one request that is sent while the app is gone.
    # One line: a second tell right after the first Enter lost that Enter (both lines ran as one command).
    Send-Line $rig $s "start /b $py -I $client $c1 $([math]::Max($wait - 4, 0)) & start /b $py -I $client $c2 $([math]::Max($wait + 4, 0))"
    Start-Sleep -Seconds 3
    Note "pane after starting clients: $(((Get-Screen $rig $s) -split "`n" | Where-Object { $_.Trim() }) -join ' / ')"
    $exited = $a1.WaitForExit(120 * 1000)
    Check "first app quits normally" ($exited -and $a1.ExitCode -eq 0) "exit $($a1.ExitCode)"
    Start-Sleep -Seconds 2
    $holder = Get-Holder $rig
    Check "holder alive with the app gone" ([bool]$holder) "$($holder.ProcessId) $($holder.ExecutablePath)"
    $users = [Rm]::Users($installFiles)
    Check "nothing holds the install folder (what msiexec would ask to close)" ($users.Count -eq 0) ($users -join '; ')
    $counted = @(Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -and $_.ExecutablePath -ieq $rig.Exe })
    Check "update helper counts no running app at the install path" ($counted.Count -eq 0) ($counted | ForEach-Object ProcessId)
    $replaced = @()
    foreach ($f in $installFiles) {
        $tmp = "$f.swap"
        Copy-Item -LiteralPath $f -Destination $tmp
        Move-Item -LiteralPath $f -Destination "$f.old" -Force
        Move-Item -LiteralPath $tmp -Destination $f -Force
        Remove-Item -LiteralPath "$f.old" -Force
        $replaced += (Split-Path $f -Leaf)
    }
    Check "every install file replaced while held shells live" ($replaced.Count -eq $installFiles.Count) ($replaced -join ', ')
    Start-Sleep -Seconds 7
    $a2 = Start-RigApp $rig "second" 60 $true $extra
    $done = Wait-Until 60 { ((Read-Shared $c1) -match '(?m)^done') -and ((Read-Shared $c2) -match '(?m)^(done|error)') }
    $live = Read-Shared $c1; $down = Read-Shared $c2
    Note "live stream: $((($live -split "`n") | Select-String '^(start|first|done|error)') -join ' | ')"
    Note "while-down request: $((($down -split "`n") | Select-String '^(start|first|done|error)') -join ' | ')"
    Check "the stream that was flowing when the app quit got all 120 chunks" ($live -match '(?m)^done 120 ') ""
    Check "the request sent with the app gone was held and then completed" ($down -match '(?m)^done 120 ') ""
    Note "upstream: $((Read-Shared $upLog) -replace "`r?`n", ' | ')"
    $gw = Get-ChildItem -LiteralPath $rig.Scratch -Recurse -Filter "gateway.log" -ErrorAction SilentlyContinue | Select-Object -First 1
    Note "gateway.log lines: $(if ($gw) { @(Get-Content $gw.FullName).Count } else { 0 })"
    $exited = $a2.WaitForExit(120 * 1000)
    Check "second app quits normally" ($exited -and $a2.ExitCode -eq 0) "exit $($a2.ExitCode)"
} finally {
    Show-Logs $rig
    Stop-Rig $rig
    Write-Host "`n== relay/update rig: $($rig.Scratch)"
    $script:results | ForEach-Object { Write-Host $_ }
}
