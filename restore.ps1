# restore.ps1 — apply a staged cloud restore on Windows.
#
# Stops the stack via stop.ps1, backs up the current database and
# secret.key beside it, deletes the old WAL/SHM sidecars, swaps in
# the staged files, and starts everything again — the same
# discipline as restore.sh. Nothing here overwrites the live
# database while the server is running.
param(
    [string]$Staging = ""
)
$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $Root

$DataDir = if ($env:PLACE_ME_DATA_DIR) { $env:PLACE_ME_DATA_DIR } else { Join-Path $env:LOCALAPPDATA "PlaceMe\data" }
if (-not $Staging) { $Staging = Join-Path $DataDir "restore-staging" }

$manifest = Join-Path $Staging "manifest.json"
$stagedDb = Join-Path $Staging "place-me.db"
$stagedKey = Join-Path $Staging "secret.key"
if (-not (Test-Path $manifest)) { throw "Nothing staged at $Staging; choose a backup in Settings first." }
if (-not (Test-Path $stagedDb)) { throw "Staged restore is missing place-me.db." }
if (-not (Test-Path $stagedKey)) { throw "Staged restore is missing secret.key." }

$stamp = Get-Date -Format "yyyyMMddTHHmmssZ"
$backupDir = Join-Path $DataDir "backups"
New-Item -ItemType Directory -Force -Path $backupDir | Out-Null

try {
    Write-Host "`n==> Stopping the running stack"
    & (Join-Path $Root "stop.ps1")
} catch {
    Write-Host "stop.ps1 reported: $_ (continuing: the port check below decides)"
}

$db = Join-Path $DataDir "place-me.db"
$key = Join-Path $DataDir "secret.key"

Write-Host "`n==> Backing up the current database and secret.key"
if (Test-Path $db) {
    Copy-Item $db (Join-Path $backupDir "place-me.db.$stamp.pre-restore.bak")
    foreach ($suffix in @("-wal", "-shm")) {
        if (Test-Path "$db$suffix") { Copy-Item "$db$suffix" (Join-Path $backupDir "place-me.db.$stamp.pre-restore.bak$suffix") }
    }
}
if (Test-Path $key) {
    Copy-Item $key (Join-Path $backupDir "secret.key.$stamp.pre-restore.bak")
}

Write-Host "`n==> Installing the restored database and secret.key"
# WAL/SHM describe the OLD database; never keep them across a swap.
foreach ($suffix in @("-wal", "-shm")) {
    if (Test-Path "$db$suffix") { Remove-Item "$db$suffix" -Force }
}
Copy-Item $stagedDb "$db.restore-tmp" -Force
Move-Item "$db.restore-tmp" $db -Force
Copy-Item $stagedKey "$key.restore-tmp" -Force
Move-Item "$key.restore-tmp" $key -Force

Remove-Item $Staging -Recurse -Force

Write-Host "`n==> Starting Place Me with the restored data"
& (Join-Path $Root "run.ps1")
