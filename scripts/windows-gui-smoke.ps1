# Farhop desktop GUI smoke test for Windows and Linux test hosts.
# Never run this against a macOS desktop. Use KRISH-NODE, KRISH-PC, or Windows CI.

$ErrorActionPreference = "Stop"

function Test-IsMacOS {
    if ($PSVersionTable.PSVersion.Major -ge 6 -and $IsMacOS) {
        return $true
    }
    if ($env:OS -eq "Darwin") {
        return $true
    }
    try {
        $uname = & uname 2>$null
        return $uname -eq "Darwin"
    } catch {
        return $false
    }
}

if (Test-IsMacOS) {
    Write-Error "GUI smoke tests must not run on the macOS desktop."
}

$RepoRoot = Split-Path -Parent $PSScriptRoot
Set-Location $RepoRoot

$IsWindowsHost = $env:OS -eq "Windows_NT"
$BinaryName = if ($IsWindowsHost) { "farhop.exe" } else { "farhop" }

function Find-FarhopBinary {
    if ($env:FARHOP_BIN -and (Test-Path -LiteralPath $env:FARHOP_BIN)) {
        return (Resolve-Path -LiteralPath $env:FARHOP_BIN).Path
    }
    $candidates = @(
        (Join-Path $RepoRoot "target\debug\$BinaryName"),
        (Join-Path $RepoRoot "target\release\$BinaryName"),
        (Join-Path $RepoRoot "src-tauri\target\debug\$BinaryName"),
        (Join-Path $RepoRoot "src-tauri\target\release\$BinaryName")
    )
    foreach ($candidate in $candidates) {
        if (Test-Path -LiteralPath $candidate) {
            return (Resolve-Path -LiteralPath $candidate).Path
        }
    }
    return $null
}

$binary = Find-FarhopBinary
if (-not $binary) {
    Write-Host "Building the Farhop desktop binary for the smoke test..."
    cargo build -p farhop
    if ($LASTEXITCODE -ne 0) {
        Write-Error "cargo build -p farhop failed. On Windows GNU hosts, put cargo and llvm-mingw first on PATH."
    }
    $binary = Find-FarhopBinary
}
if (-not $binary) {
    Write-Error "Could not find the farhop binary after building."
}

$tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("farhop-smoke-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $tempRoot | Out-Null

$previousDataDir = $env:FARHOP_DATA_DIR
$previousDryRun = $env:FARHOP_DRY_RUN_LAUNCH
$previousSmoke = $env:FARHOP_SMOKE_TEST

$env:FARHOP_DATA_DIR = $tempRoot
$env:FARHOP_DRY_RUN_LAUNCH = "1"
$env:FARHOP_SMOKE_TEST = "1"

$exitCode = 1
$process = $null
try {
    Write-Host "Running Farhop GUI smoke test with isolated data dir $tempRoot"
    $process = Start-Process -FilePath $binary -PassThru -NoNewWindow
    $null = $process.Handle
    $finished = $process.WaitForExit(90000)
    if (-not $finished) {
        try {
            $process.Kill()
        } catch {
            Write-Host "Could not stop a timed-out Farhop smoke process."
        }
        throw "Farhop GUI smoke test timed out after 90 seconds."
    }
    $process.WaitForExit()
    $process.Refresh()
    $exitCode = $process.ExitCode
    if ($null -eq $exitCode) {
        $exitCode = 1
    }
    $dbPath = Join-Path $tempRoot "farhop.db"
    $okPath = Join-Path $tempRoot "smoke-ok.txt"
    if (-not (Test-Path -LiteralPath $dbPath)) {
        throw "Smoke test did not create farhop.db."
    }
    if (-not (Test-Path -LiteralPath $okPath)) {
        throw "Smoke test did not write smoke-ok.txt."
    }
    if ($exitCode -ne 0) {
        throw "Farhop GUI smoke test failed with exit code $exitCode."
    }
    Write-Host "Farhop GUI smoke test passed."
} finally {
    if ($process -and -not $process.HasExited) {
        try {
            $process.Kill()
        } catch {
            Write-Host "Could not stop leftover Farhop smoke process."
        }
    }
    if (Test-Path -LiteralPath $tempRoot) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction SilentlyContinue
    }
    if ($null -eq $previousDataDir) {
        Remove-Item Env:FARHOP_DATA_DIR -ErrorAction SilentlyContinue
    } else {
        $env:FARHOP_DATA_DIR = $previousDataDir
    }
    if ($null -eq $previousDryRun) {
        Remove-Item Env:FARHOP_DRY_RUN_LAUNCH -ErrorAction SilentlyContinue
    } else {
        $env:FARHOP_DRY_RUN_LAUNCH = $previousDryRun
    }
    if ($null -eq $previousSmoke) {
        Remove-Item Env:FARHOP_SMOKE_TEST -ErrorAction SilentlyContinue
    } else {
        $env:FARHOP_SMOKE_TEST = $previousSmoke
    }
}

exit $exitCode
