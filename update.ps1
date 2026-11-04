# update.ps1 — update a Career OS checkout, keeping the database.
#
# Stops the app, refuses to run over uncommitted tracked changes, backs up the
# SQLite database, fast-forwards, rebuilds, and starts the app again.
$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $Root

$DataDir = if ($env:CAREER_OS_DATA_DIR) {
    $env:CAREER_OS_DATA_DIR
} else {
    Join-Path $env:LOCALAPPDATA "CareerOS\data"
}
$BackendPort = if ($env:CAREER_OS_PORT) { [int]$env:CAREER_OS_PORT } else { 4000 }

$dirty = @(git status --porcelain)
if ($LASTEXITCODE -ne 0) { throw "git status failed." }
if ($dirty.Count -gt 0) {
    $dirty | ForEach-Object { Write-Host "  $_" }
    throw "There are uncommitted tracked changes. Commit or stash them, then rerun."
}

& (Join-Path $Root "stop.ps1")

$db = Join-Path $DataDir "career-os.db"
if (Test-Path $db) {
    $stamp = Get-Date -Format "yyyyMMddTHHmmssZ"
    $backup = Join-Path $DataDir "career-os.db.pre-update-$stamp.bak"
    Copy-Item $db $backup
    foreach ($suffix in @("-wal", "-shm")) {
        if (Test-Path "$db$suffix") { Copy-Item "$db$suffix" "$backup$suffix" }
    }
    Write-Host "Database backed up to $backup"
}

Write-Host "`n==> Pulling"
git pull --ff-only
if ($LASTEXITCODE -ne 0) { throw "git pull failed." }

Write-Host "`n==> Installing frontend dependencies"
npm ci
if ($LASTEXITCODE -ne 0) { throw "npm ci failed." }

Write-Host "`n==> Building the backend"
cargo build --release -p career-os-cli
if ($LASTEXITCODE -ne 0) { throw "The backend build failed." }

Write-Host "`n==> Building the frontend"
$env:CAREER_OS_API_ORIGIN = "http://127.0.0.1:$BackendPort"
npm run build
if ($LASTEXITCODE -ne 0) { throw "The frontend build failed." }

& (Join-Path $Root "run.ps1")
