<#
.SYNOPSIS
  Bump the version, check, build and (optionally) install Agent Command Board.
  Every agent runs this after changing the project, so each change shows up as a new version number
  (bottom of the sidebar: v0.1.2, v0.1.3, ...).

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\rebuild.ps1 -Note "plan page + resize panels" -By claude
  powershell -ExecutionPolicy Bypass -File scripts\rebuild.ps1 -Part minor -Note "..." -By codex
  powershell -ExecutionPolicy Bypass -File scripts\rebuild.ps1 -NoBump      # rebuild same version

.NOTES
  - Builds into .\target (the folder the app is usually started from). A running copy of the app is NOT stopped:
    its exe is renamed to *.old (Windows allows renaming a running exe), the new one is built beside it, and the
    script tells you to restart the app.
  - -Install also installs the new build to the per-user install folder, only if that installed copy is not running.
  - Two agents running this at once: the second waits for the first (named mutex).
#>
param(
  [ValidateSet("patch", "minor", "major")] [string]$Part = "patch",
  [switch]$NoBump,
  [string]$Note = "rebuild",
  [string]$By = "unknown",
  [switch]$Install,
  [switch]$SkipCheck
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$utf8 = New-Object System.Text.UTF8Encoding($false)
function Read-Text([string]$p) { [IO.File]::ReadAllText((Join-Path $root $p)) }
function Write-Text([string]$p, [string]$t) { [IO.File]::WriteAllText((Join-Path $root $p), $t, $utf8) }
# Replace only the first match (Regex.Replace with count 1), so dependency versions are never touched.
function Set-First([string]$p, [string]$pattern, [string]$value) {
  $t = Read-Text $p
  $re = New-Object System.Text.RegularExpressions.Regex($pattern, [System.Text.RegularExpressions.RegexOptions]::Multiline)
  if (-not $re.IsMatch($t)) { throw "version not found in $p" }
  $t = $re.Replace($t, '${1}' + $value + '${3}', 1)
  Write-Text $p $t
}

$mutex = New-Object System.Threading.Mutex($false, "Local\AgentCommandBoard-rebuild")
Write-Host "waiting for any other rebuild to finish..."
try { [void]$mutex.WaitOne() } catch [System.Threading.AbandonedMutexException] { }
try {
  # 1. version
  $m = [regex]::Match((Read-Text "Cargo.toml"), '(?m)^version = "(\d+)\.(\d+)\.(\d+)"')
  if (-not $m.Success) { throw "no [workspace.package] version in Cargo.toml" }
  $old = "$($m.Groups[1].Value).$($m.Groups[2].Value).$($m.Groups[3].Value)"
  $maj = [int]$m.Groups[1].Value; $min = [int]$m.Groups[2].Value; $pat = [int]$m.Groups[3].Value
  if ($NoBump) { $new = $old }
  else {
    switch ($Part) { "major" { $maj++; $min = 0; $pat = 0 } "minor" { $min++; $pat = 0 } default { $pat++ } }
    $new = "$maj.$min.$pat"
    Set-First "Cargo.toml" '^(version = ")(\d+\.\d+\.\d+)(")' $new
    Set-First "app/package.json" '^(  "version": ")([^"]+)(")' $new
    Set-First "app/src-tauri/tauri.conf.json" '^(  "version": ")([^"]+)(")' $new
    if (Test-Path (Join-Path $root "app/package-lock.json")) {
      # root entry and packages[""] entry, both at the top of the file
      $t = Read-Text "app/package-lock.json"
      $re = New-Object System.Text.RegularExpressions.Regex('^(  "version": "|      "version": ")([^"]+)(")', [System.Text.RegularExpressions.RegexOptions]::Multiline)
      Write-Text "app/package-lock.json" ($re.Replace($t, '${1}' + $new + '${3}', 2))
    }
  }
  Write-Host "version $old -> $new"

  # 2. checks
  Push-Location (Join-Path $root "app")
  try {
    if (-not $SkipCheck) {
      npm run check
      if ($LASTEXITCODE -ne 0) { throw "npm run check failed (version files already say $new; fix and run again with -NoBump)" }
    }

    # 3. a running app keeps its exe locked: move it aside so the build can write the new one
    $rel = Join-Path $root "target\release"
    $running = @()
    foreach ($exe in @("agent-command-board.exe", "acb.exe")) {
      $f = Join-Path $rel $exe
      if (Test-Path $f) {
        try { [IO.File]::Open($f, "Open", "ReadWrite", "None").Close() }
        catch {
          $aside = "$f.old-" + (Get-Date -Format "HHmmss")
          Rename-Item $f $aside
          $running += $exe
          Write-Host "$exe is in use: moved aside to $(Split-Path -Leaf $aside)"
        }
      }
    }
    # old leftovers that nothing uses any more
    Get-ChildItem $rel -Filter "*.old-*" -ErrorAction SilentlyContinue | ForEach-Object { try { Remove-Item $_.FullName -ErrorAction Stop } catch { } }
    $bin = Join-Path $root "app\src-tauri\binaries"
    Get-ChildItem $bin -Filter "acb-*" -ErrorAction SilentlyContinue | ForEach-Object {
      try { [IO.File]::Open($_.FullName, "Open", "ReadWrite", "None").Close() } catch { Rename-Item $_.FullName ($_.FullName + ".old-" + (Get-Date -Format "HHmmss")) }
    }

    # 4. build (exe + installers)
    $env:CARGO_TARGET_DIR = Join-Path $root "target"
    # Rust writes source paths into the program (for panic messages); without this the builder's home folder name
    # ends up in every copy. 0x1f separates flags, so paths with spaces work. The last match wins: repo after home.
    $env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$env:USERPROFILE=~", "--remap-path-prefix=$root=.") -join [char]0x1f
    # The same for the C code in libraries (MSVC writes full source paths into assert messages).
    $env:CC_SHELL_ESCAPED_FLAGS = "1"
    $env:CFLAGS = "'/d1trimfile:$env:USERPROFILE\'"
    npx tauri build
    if ($LASTEXITCODE -ne 0) { throw "tauri build failed" }
  } finally {
    Remove-Item Env:CARGO_ENCODED_RUSTFLAGS, Env:CC_SHELL_ESCAPED_FLAGS, Env:CFLAGS -ErrorAction SilentlyContinue
    Pop-Location
  }

  $exePath = Join-Path $rel "agent-command-board.exe"
  # private data in the source or the built programs: say so, but keep the build (it is fine for local use)
  node (Join-Path $root "scripts\check-public.mjs") --bin $exePath (Join-Path $rel "acb.exe")
  $publicNote = if ($LASTEXITCODE -eq 0) { "clean" } else { "PRIVATE DATA FOUND (listed above): fix before sharing this build or pushing" }
  $built = (Get-Item $exePath).VersionInfo.ProductVersion
  if ($built -ne $new) { throw "built exe says $built, expected $new" }
  $setup = Get-ChildItem (Join-Path $rel "bundle\nsis") -Filter "*_${new}_*-setup.exe" | Select-Object -First 1

  # 5. changelog line, so you can see which change went into which version
  $log = Join-Path $root "CHANGELOG.md"
  if (-not (Test-Path $log)) { [IO.File]::WriteAllText($log, "# Changelog`n`nOne line per build (scripts\rebuild.ps1). Newest first.`n`n", $utf8) }
  $lines = [IO.File]::ReadAllLines($log, $utf8)
  $entry = "- $new - $(Get-Date -Format 'yyyy-MM-dd HH:mm') - $By - $Note"
  $at = [Array]::FindIndex($lines, [Predicate[string]] { param($l) $l.StartsWith("- ") })
  if ($at -lt 0) { $lines = $lines + $entry } elseif ($at -eq 0) { $lines = @($entry) + $lines } else { $lines = $lines[0..($at - 1)] + $entry + $lines[$at..($lines.Length - 1)] }
  [IO.File]::WriteAllText($log, ($lines -join "`n") + "`n", $utf8)

  # 6. install
  $installed = Join-Path $env:LOCALAPPDATA "Agent Command Board\agent-command-board.exe"
  $installNote = ""
  if ($Install -and $setup) {
    $live = Get-Process agent-command-board -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $installed }
    if ($live) { $installNote = "installed copy is running: close it, then run `"$($setup.FullName)`"" }
    else {
      Start-Process $setup.FullName -ArgumentList "/S" -Wait
      $installNote = "installed to $(Split-Path $installed) (v$((Get-Item $installed).VersionInfo.ProductVersion))"
    }
  }

  # one exe only: drop installers of older versions, warn about private target-* builds
  Get-ChildItem (Join-Path $rel "bundle") -Recurse -File -Include "*.msi","*-setup.exe" -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -notmatch [regex]::Escape("_${new}_") } | ForEach-Object { try { Remove-Item $_.FullName -ErrorAction Stop } catch { } }
  $stale = Get-ChildItem $root -Directory -Filter "target-*" -ErrorAction SilentlyContinue
  if ($stale) { Write-Host "WARNING: stale private builds exist ($(($stale.Name) -join ', ')); only target\release is current. Ask the human to delete them." }
  Write-Host ""
  Write-Host "BUILT v$new"
  Write-Host "  app:       $exePath"
  if ($setup) { Write-Host "  installer: $($setup.FullName)" }
  Write-Host "  private data scan: $publicNote"
  if ($installNote) { Write-Host "  $installNote" }
  if ($running.Count) { Write-Host "  RESTART NEEDED: the app you have open is the old version; close it and start $exePath" }
  Write-Host "  check: the sidebar (bottom left) shows v$new"
} finally { $mutex.ReleaseMutex() }
