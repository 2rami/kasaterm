# Direct vs held pane with the bundled ConPTY and with the system ConPTY, two rounds each, on this PC.
param([string]$Root)
$ErrorActionPreference = "Stop"
$rel = Join-Path $Root "target\release"
# cargo test --no-run puts the test binary in deps\ or, with the newer build-dir layout, under build\kasaterm\<hash>\out\.
$test = Get-ChildItem (Join-Path $rel "deps"), (Join-Path $rel "build\kasaterm") -Recurse -Filter "kasaterm-*.exe" -ErrorAction SilentlyContinue |
    Sort-Object LastWriteTime | Select-Object -Last 1
$testConpty = Join-Path $test.DirectoryName "conpty"
$out = Join-Path $Root "bench-results.txt"
Remove-Item $out -ErrorAction SilentlyContinue
$conpty = "$env:ProgramFiles\kasaterm\bin\conpty"
$env:KASATERM_HOLDER_EXE = Join-Path $rel "kasaterm.exe"
foreach ($round in 1..2) {
    foreach ($mode in @("bundled", "system")) {
        foreach ($d in @((Join-Path $rel "conpty"), $testConpty)) {
            Remove-Item -LiteralPath $d -Recurse -Force -ErrorAction SilentlyContinue
            if ($mode -eq "bundled") { New-Item -ItemType Directory -Force $d | Out-Null; Copy-Item "$conpty\*" $d }
        }
        $log = Join-Path $Root "bench-$mode-$round.log"
        $prev = $ErrorActionPreference; $ErrorActionPreference = "Continue"
        & $test.FullName "held_and_direct_panes_measured_with_the_same_rig" --ignored --nocapture --test-threads=1 *> $log
        $ErrorActionPreference = $prev
        Add-Content $out "== round $round $mode (exit $LASTEXITCODE)"
        Get-Content $log | Select-String 'pty-holder bench|: ' | Where-Object { $_.Line -match 'bench|ms' } | ForEach-Object { Add-Content $out $_.Line }
    }
}
foreach ($d in @((Join-Path $rel "conpty"), $testConpty)) { Remove-Item -LiteralPath $d -Recurse -Force -ErrorAction SilentlyContinue }
Get-Content $out
