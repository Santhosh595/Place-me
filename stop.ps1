# stop.ps1 — stop the backend and frontend that run.ps1 started.
$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
$DataDir = if ($env:CAREER_OS_DATA_DIR) {
    $env:CAREER_OS_DATA_DIR
} else {
    Join-Path $env:LOCALAPPDATA "CareerOS\data"
}
$PidFile = Join-Path $DataDir "run-pids.json"

if (-not (Test-Path $PidFile)) {
    Write-Host "Nothing was running."
    exit 0
}

$tracked = Get-Content $PidFile -Raw | ConvertFrom-Json
$stopped = 0

function Stop-Tracked([int]$ProcessId, [string]$Expected) {
    $process = Get-CimInstance Win32_Process -Filter "ProcessId = $ProcessId" -ErrorAction SilentlyContinue
    if (-not $process) { return $false }
    $command = [string]$process.CommandLine
    if ($command -and $command.IndexOf($Expected, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
        Stop-Process -Id $ProcessId -Force -ErrorAction SilentlyContinue
        return $true
    }
    return $false
}

if ($tracked.backend) {
    if (Stop-Tracked ([int]$tracked.backend) "career-os") { $stopped++ }
}
if ($tracked.frontend) {
    if (Stop-Tracked ([int]$tracked.frontend) "next") { $stopped++ }
}

Remove-Item $PidFile -Force -ErrorAction SilentlyContinue
if ($stopped -gt 0) { Write-Host "Stopped." } else { Write-Host "Nothing was running." }
