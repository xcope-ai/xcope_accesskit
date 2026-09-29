# Runs a Windows bundle made by `nix run .#windows-bundle -- <dir>`, on the
# Windows machine it was copied to:
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File <dir>\run.ps1
#
# First every file the manifest names is hashed and compared, so a bundle cut
# short or corrupted on the way is refused before anything in it runs. Then
# each entry of the manifest's `runs` is started in order, with the bundle as
# its working directory, and given its timeout; its standard output and error
# are printed once it ends, followed by its exit status. The first run that
# exits non-zero or outlives its timeout stops the script with that run named
# and a non-zero exit; a run past its timeout is stopped by its process id
# first. The order is the manifest's and the stop is deliberate: the adapter's
# tests create windows on the session's desktop and take its focus, and a run
# after a wedged one would be reading what the wedged one left.
#
# Windows PowerShell 5.1, because every Windows installation carries it and
# PowerShell 7 is an install of its own; so no `&&`, no ternary, and no
# `-Encoding` value 5.1 lacks. A run's output is read back as UTF-8, which is
# what a Rust program writes, and printed as UTF-8.
#
# **It ends by saying how many runs it ran, twice.** A line,
# `windows-bundle: ran <n> of <m> runs from commit <c>`, and the same three
# values in `ran.txt` beside this script, written only after the last run
# exited 0. The CI step that reads the file - in a different shell from the
# one that ran this - fails unless `n` equals `m`, `m` is not zero, and the
# commit is the one being built. A Windows runner handed a step's script as a
# file with no extension gives it to the file association instead of to
# PowerShell, returns at once and reports success, which the toolkit this fork
# serves once watched happen to every step of a job; a job that ran no
# executable must not be able to look like one that ran them all, and the one
# way to know is a count written by the thing that did the running.

param(
    [string]$Bundle = $PSScriptRoot
)

$ErrorActionPreference = "Stop"

# What this prints goes to a log read as UTF-8. 5.1 writes redirected output in
# the console's code page unless told otherwise, and a test
# failure may quote text outside Latin-1, which that page turns into `?`.
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

# Where each run's output is sent, under TEMP; removed on every way out.
$scratch = $null

function Fail([string]$why) {
    Write-Host "windows-bundle: FAILED: $why"
    if ($scratch) {
        Remove-Item -Recurse -Force -LiteralPath $scratch -ErrorAction SilentlyContinue
    }
    exit 1
}

$manifestPath = Join-Path $Bundle "manifest.json"
if (-not (Test-Path -LiteralPath $manifestPath)) {
    Fail "no manifest.json in $Bundle"
}
$manifest = Get-Content -Raw -Encoding UTF8 -LiteralPath $manifestPath | ConvertFrom-Json
# A count left by an earlier run of this bundle must not stand for this one.
Remove-Item -Force -LiteralPath (Join-Path $Bundle "ran.txt") -ErrorAction SilentlyContinue
Write-Host ("windows-bundle: commit {0} ({1} tree), {2}, {3}, built {4}" -f `
    $manifest.commit, $manifest.tree, $manifest.target, $manifest.profile, $manifest.built)

foreach ($file in $manifest.files) {
    $path = Join-Path $Bundle $file.name
    if (-not (Test-Path -LiteralPath $path)) {
        Fail "$($file.name) is in the manifest and not in the bundle"
    }
    $got = (Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash.ToLowerInvariant()
    if ($got -ne $file.sha256) {
        Fail "$($file.name) hashes to $got where the manifest says $($file.sha256)"
    }
    Write-Host ("sha256 {0} {1,10} {2}" -f $got, $file.bytes, $file.name)
}

$scratch = Join-Path ([System.IO.Path]::GetTempPath()) ("windows-bundle-" + $PID)
New-Item -ItemType Directory -Force -Path $scratch | Out-Null

$index = 0
foreach ($run in $manifest.runs) {
    $index += 1
    # An empty `args` reads back from JSON as an empty array or as nothing,
    # and `@($null)` is one element, so the words are filtered rather than
    # counted.
    $words = @($run.args | Where-Object { $null -ne $_ })
    $line = (@($run.exe) + $words) -join " "
    $out = Join-Path $scratch "$index.out"
    $err = Join-Path $scratch "$index.err"
    $start = @{
        FilePath               = (Join-Path $Bundle $run.exe)
        WorkingDirectory       = $Bundle
        NoNewWindow            = $true
        PassThru               = $true
        RedirectStandardOutput = $out
        RedirectStandardError  = $err
    }
    if ($words.Count -gt 0) {
        $start.ArgumentList = $words
    }

    Write-Host ""
    Write-Host "windows-bundle: run $index, $line, at most $($run.timeout) s"
    $clock = [System.Diagnostics.Stopwatch]::StartNew()
    $process = Start-Process @start
    # Read once while the process is alive: without a handle taken before it
    # exits, a process started this way reports no exit code in 5.1.
    $null = $process.Handle
    $finished = $process.WaitForExit([int]$run.timeout * 1000)
    if (-not $finished) {
        Stop-Process -Id $process.Id -Force
        $process.WaitForExit()
    }
    $seconds = [math]::Round($clock.Elapsed.TotalSeconds, 1)

    foreach ($stream in @($out, $err)) {
        if (Test-Path -LiteralPath $stream) {
            Get-Content -Encoding UTF8 -LiteralPath $stream | ForEach-Object { Write-Host "  $_" }
        }
    }

    if (-not $finished) {
        Fail "$line was still running after $($run.timeout) s and was stopped"
    }
    $code = $process.ExitCode
    if ($code -ne 0) {
        # A negative status is an NTSTATUS, read in hex: 0xC0000135 is a DLL
        # not found, 0xC0000005 an access violation.
        Fail ("{0} exited {1} (0x{2:X8}) after {3} s" -f $line, $code, $code, $seconds)
    }
    Write-Host "windows-bundle: run $index exited 0 after $seconds s"
}

Remove-Item -Recurse -Force -LiteralPath $scratch -ErrorAction SilentlyContinue
$expected = @($manifest.runs).Count
Write-Host ""
Write-Host "windows-bundle: every run exited 0"
Write-Host "windows-bundle: ran $index of $expected runs from commit $($manifest.commit)"
# ASCII, one line, no byte-order mark: cmd reads it with `for /f`.
[System.IO.File]::WriteAllText((Join-Path $Bundle "ran.txt"), "$index $expected $($manifest.commit)`r`n")
exit 0
