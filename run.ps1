# run.ps1 — start Place Me on Windows and open it like an app.
#
# Starts the Rust backend and the Next.js frontend if they are not already
# running, waits for both, then opens the UI in a Chrome or Edge app window.
# The same data directory is reused on every launch; it is never reset here.
[CmdletBinding()]
param(
    [switch]$NoOpen,
    [switch]$NoBuild
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $Root

$BackendPort = if ($env:PLACE_ME_PORT) { [int]$env:PLACE_ME_PORT } else { 4000 }
$FrontendPort = if ($env:PORT) { [int]$env:PORT } else { 3000 }
$BackendBind = "127.0.0.1:$BackendPort"
$Url = "http://127.0.0.1:$FrontendPort"
$DataDir = if ($env:PLACE_ME_DATA_DIR) {
    $env:PLACE_ME_DATA_DIR
} else {
    Join-Path $env:LOCALAPPDATA "PlaceMe\data"
}
$PidFile = Join-Path $DataDir "run-pids.json"
$BackendExe = Join-Path $Root "target\release\place-me.exe"

New-Item -ItemType Directory -Force -Path $DataDir | Out-Null

function Test-Ready {
    try {
        $health = Invoke-WebRequest -UseBasicParsing -Uri "http://$BackendBind/health" -TimeoutSec 2
        $front = Invoke-WebRequest -UseBasicParsing -Uri "$Url/" -TimeoutSec 2
        return ($health.StatusCode -ge 200 -and $health.StatusCode -lt 400 -and
                $front.StatusCode -ge 200 -and $front.StatusCode -lt 400)
    } catch {
        return $false
    }
}

function Test-PortBusy([int]$Port) {
    try {
        return [bool](Get-NetTCPConnection -State Listen -LocalPort $Port -ErrorAction Stop)
    } catch {
        return $false
    }
}

function Join-IfSet([string]$Base, [string]$Child) {
    if ($Base) { return (Join-Path $Base $Child) }
    return $null
}

function Find-AppBrowser {
    $candidates = @(
        (Join-IfSet $env:ProgramFiles "Google\Chrome\Application\chrome.exe"),
        (Join-IfSet ${env:ProgramFiles(x86)} "Google\Chrome\Application\chrome.exe"),
        (Join-IfSet $env:LOCALAPPDATA "Google\Chrome\Application\chrome.exe"),
        (Join-IfSet $env:ProgramFiles "Microsoft\Edge\Application\msedge.exe"),
        (Join-IfSet ${env:ProgramFiles(x86)} "Microsoft\Edge\Application\msedge.exe")
    )
    foreach ($candidate in $candidates) {
        if ($candidate -and (Test-Path $candidate)) { return $candidate }
    }
    return $null
}

if (-not (Test-Ready)) {
    if ((Test-PortBusy $BackendPort) -or (Test-PortBusy $FrontendPort)) {
        throw "A process is already using port $BackendPort or $FrontendPort but Place Me is not answering. Stop it first."
    }
    if (-not (Test-Path $BackendExe)) {
        if ($NoBuild) { throw "The backend build is missing. Run install.ps1 first." }
        cargo build --release -p place-me-cli
        if ($LASTEXITCODE -ne 0) { throw "The backend build failed." }
    }
    # Prebuilt frontend bundle (extracted by install.ps1 into
    # .next-standalone): used only when there is no fresh source build. A
    # source .next\BUILD_ID always wins, so update.ps1's rebuild can never
    # be shadowed by a stale bundle from an earlier install.
    $hasBundle = (Test-Path (Join-Path $Root ".next-standalone\server.js")) -and
        -not (Test-Path (Join-Path $Root ".next\BUILD_ID"))
    if (-not (Test-Path (Join-Path $Root ".next\BUILD_ID")) -and -not $hasBundle) {
        if ($NoBuild) { throw "The frontend build is missing. Run install.ps1 first." }
        $env:PLACE_ME_API_ORIGIN = "http://$BackendBind"
        npm run build
        if ($LASTEXITCODE -ne 0) { throw "The frontend build failed." }
    }

    $env:PLACE_ME_DATA_DIR = $DataDir
    $backend = Start-Process -FilePath $BackendExe `
        -ArgumentList @("--bind", $BackendBind, "start") `
        -WorkingDirectory $Root -WindowStyle Hidden -PassThru `
        -RedirectStandardOutput (Join-Path $DataDir "backend.out.log") `
        -RedirectStandardError (Join-Path $DataDir "backend.err.log")

    $env:PLACE_ME_API_ORIGIN = "http://$BackendBind"
    $env:NODE_ENV = "production"
    $env:PORT = "$FrontendPort"
    if ($hasBundle) {
        # Standalone bundle: HOSTNAME is the server.js equivalent of -H.
        $env:HOSTNAME = "127.0.0.1"
        $frontendArgs = @(".next-standalone\server.js")
    } else {
        $frontendArgs = @("node_modules/next/dist/bin/next", "start", "-H", "127.0.0.1", "-p", "$FrontendPort")
    }
    $frontend = Start-Process -FilePath "node" `
        -ArgumentList $frontendArgs `
        -WorkingDirectory $Root -WindowStyle Hidden -PassThru `
        -RedirectStandardOutput (Join-Path $DataDir "frontend.out.log") `
        -RedirectStandardError (Join-Path $DataDir "frontend.err.log")

    @{
        backend = $backend.Id
        frontend = $frontend.Id
        startedAt = (Get-Date).ToString("o")
    } | ConvertTo-Json | Set-Content -Path $PidFile -Encoding UTF8
}

$ready = $false
for ($i = 0; $i -lt 180; $i++) {
    if (Test-Ready) { $ready = $true; break }
    Start-Sleep -Milliseconds 500
}
if (-not $ready) {
    & (Join-Path $Root "stop.ps1")
    throw "Place Me did not become ready at $Url. See the logs in $DataDir."
}

if (-not $NoOpen) {
    $browser = Find-AppBrowser
    if ($browser) {
        Start-Process -FilePath $browser -ArgumentList @("--app=$Url")
    } else {
        Start-Process $Url
    }
}
