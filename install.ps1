# install.ps1 — install Career OS on Windows and create a clickable app.
#
# Run this from a clone:
#   git clone https://github.com/Santhosh595/career-os.git $env:USERPROFILE\career-os
#   cd $env:USERPROFILE\career-os
#   powershell -ExecutionPolicy Bypass -File .\install.ps1
#
# It installs Node dependencies, builds both halves, and writes Career OS
# shortcuts to the desktop and Start menu. It never seeds demo data.
[CmdletBinding()]
param(
    [switch]$NoStart
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $Root

function Require-Command([string]$Name, [string]$Message) {
    if (-not (Get-Command $Name -ErrorAction SilentlyContinue)) {
        throw $Message
    }
}

Require-Command "git" "git is required. Install Git for Windows, then rerun."
Require-Command "cargo" "Rust is required. Install it from https://rustup.rs, then rerun."
Require-Command "node" "Node.js 20+ is required. Install it from https://nodejs.org, then rerun."
Require-Command "npm" "npm is required. Install Node.js 20+ from https://nodejs.org, then rerun."

$nodeMajor = [int](((node --version) -replace "^v", "").Split(".")[0])
if ($nodeMajor -lt 20) {
    throw "Node.js 20 or newer is required; found $(node --version)."
}

$BackendPort = if ($env:CAREER_OS_PORT) { [int]$env:CAREER_OS_PORT } else { 4000 }
$FrontendPort = if ($env:PORT) { [int]$env:PORT } else { 3000 }
$DataDir = if ($env:CAREER_OS_DATA_DIR) {
    $env:CAREER_OS_DATA_DIR
} else {
    Join-Path $env:LOCALAPPDATA "CareerOS\data"
}
New-Item -ItemType Directory -Force -Path $DataDir | Out-Null

Write-Host "`n==> Installing frontend dependencies (npm ci)"
npm ci
if ($LASTEXITCODE -ne 0) { throw "npm ci failed." }

Write-Host "`n==> Building the backend (cargo build --release)"
cargo build --release -p career-os-cli
if ($LASTEXITCODE -ne 0) { throw "The backend build failed." }

Write-Host "`n==> Building the frontend (npm run build)"
$env:CAREER_OS_API_ORIGIN = "http://127.0.0.1:$BackendPort"
npm run build
if ($LASTEXITCODE -ne 0) { throw "The frontend build failed." }

$Launcher = Join-Path $Root "run.ps1"
$Icon = Join-Path $Root "assets\career-os.ico"
$PowerShell = (Get-Command powershell.exe).Source

function New-CareerShortcut([string]$Path) {
    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut($Path)
    $shortcut.TargetPath = $PowerShell
    $shortcut.Arguments = "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$Launcher`""
    $shortcut.WorkingDirectory = $Root
    if (Test-Path $Icon) { $shortcut.IconLocation = $Icon }
    $shortcut.Description = "Career OS — student career workspace"
    $shortcut.Save()
}

$Desktop = [Environment]::GetFolderPath("Desktop")
$StartMenu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
New-CareerShortcut (Join-Path $Desktop "Career OS.lnk")
New-CareerShortcut (Join-Path $StartMenu "Career OS.lnk")

Write-Host "`n  Career OS is installed."
Write-Host "    app       http://127.0.0.1:$FrontendPort"
Write-Host "    data      $DataDir"
Write-Host "    shortcut  $Desktop\Career OS.lnk"
Write-Host "    stop      powershell -ExecutionPolicy Bypass -File `"$Root\stop.ps1`""

if (-not $NoStart) {
    & $Launcher
}
