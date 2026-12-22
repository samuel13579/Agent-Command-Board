# interop.ps1 - the new acb tool and the original PowerShell bb tool take turns on one temporary board, and the
# views both print (todo, read, find, days) must match. Windows only; needs the original tool folder.
#   powershell -NoProfile -ExecutionPolicy Bypass -File tests\interop.ps1 -Tool <folder with bb.ps1> [-Acb target\debug\acb.exe]
param([Parameter(Mandatory = $true)][string]$Tool, [string]$Acb = (Join-Path $PSScriptRoot '..\target\debug\acb.exe'))
$ErrorActionPreference = 'Stop'
$Acb = (Resolve-Path $Acb).Path
$root = Join-Path ([IO.Path]::GetTempPath()) ("acb-interop-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Force (Join-Path $root '_tool'), (Join-Path $root 'cfg'), (Join-Path $root 'proj') | Out-Null
Copy-Item (Join-Path $Tool '*.ps1') (Join-Path $root '_tool')
$board = Join-Path $root 'Demo'
New-Item -ItemType Directory -Force "$board\logs", "$board\summaries", "$board\notes" | Out-Null
"# Demo board`r`npath: $root\proj`r`n" | Set-Content "$board\PROJECT.md" -Encoding UTF8
$env:ACB_HOME = Join-Path $root 'cfg'
$env:BB_BOARD = "$board\"
$env:ACB_BOARD = $board
$fail = 0

function Invoke-Old { param([Parameter(ValueFromRemainingArguments = $true)][string[]]$a) (& powershell -NoProfile -ExecutionPolicy Bypass -File "$root\_tool\bb.ps1" @a 6>&1 | Out-String).Trim() }
function Invoke-New { param([Parameter(ValueFromRemainingArguments = $true)][string[]]$a) (& $Acb @a 2>&1 | Out-String).Trim() }
function Same([string]$what, [string[]]$a) {
  $p = Invoke-Old @a; $r = Invoke-New @a
  if ($p -ceq $r) { Write-Host "PASS $what" -ForegroundColor Green }
  else { $script:fail++; Write-Host "FAIL $what" -ForegroundColor Red; Write-Host "--- bb.ps1:`n$p`n--- acb:`n$r" }
}
function Check([string]$what, [bool]$ok, [string]$detail = '') {
  if ($ok) { Write-Host "PASS $what" -ForegroundColor Green } else { $script:fail++; Write-Host "FAIL $what $detail" -ForegroundColor Red }
}

Invoke-Old hi claude 'opus; interop test; nothing' | Out-Null
Invoke-New hi codex 'gpt; second line' | Out-Null
Invoke-Old say claude q '@codex which file?' | Out-Null
Invoke-New say antigravity note 'multi line // text | with pipe' | Out-Null
Same 'read after mixed posts' read
Same 'todo codex (question for it)' todo codex
Same 'todo claude' todo claude
$a = Invoke-New say codex a 3 'it is main.rs'
Check 'answer id continues numbering' ($a -eq "posted $((Get-Date).ToString('MMdd')).5") $a
Same 'todo codex after answer' todo codex
$v = Invoke-Old vote claude 'pick db' 'a,b' 'a: + fast; b: + safe' 5
$vid = [regex]::Match($v, 'vote opened (\d{4}\.\d+)').Groups[1].Value
Check 'vote opened by bb.ps1' ($vid -ne '') $v
Same 'todo codex owes vote' todo codex
Same 'todo antigravity owes vote' todo antigravity
Invoke-New cast codex $vid a | Out-Null
Same 'read after cast' read
Same 'todo claude after cast' todo claude
Invoke-Old h 'task @claude head workers=codex: build the thing' | Out-Null
$t = (Invoke-New read 1) -replace ' .*$', ''
Invoke-New assign claude $t codex ui 'part a; files x; done when y' | Out-Null
Invoke-Old ready claude $t | Out-Null
Same 'todo codex sees assignment' todo codex
Invoke-New done codex "$t.notreal" 'not an id' | Out-Null
$asg = [regex]::Match((Invoke-Old read 3), '(\d{4}\.\d+) \d{4} cl N >\S+ assign').Groups[1].Value
Invoke-Old done codex $asg 'part a done' | Out-Null
Same 'todo claude REVIEW NOW' todo claude
Invoke-New runreq codex $root 'npm i' 'deps' | Out-Null
Same 'find' find 'part a'
Same 'days' days
# Raw log: one line per record, ids line up
$lines = [IO.File]::ReadAllLines((Join-Path $board "logs\$((Get-Date).ToString('yyyy-MM-dd')).log"))
Check 'log has no blank lines' (@($lines | Where-Object { -not $_.Trim() }).Count -eq 0)
Check 'every line has 5 fields' (@($lines | Where-Object { $_.Split('|', 5).Count -lt 5 }).Count -eq 0)
$last = Invoke-New read 1
Check 'last id equals line count' ($last.StartsWith("$((Get-Date).ToString('MMdd')).$($lines.Count) ")) "$last vs $($lines.Count) lines"
Remove-Item -Recurse -Force $root
if ($fail) { Write-Host "$fail FAILED" -ForegroundColor Red; exit 1 } else { Write-Host 'ALL PASS' -ForegroundColor Green }
