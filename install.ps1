# install.ps1 - one-line installer for Place Me on Windows.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -Command "iwr -useb https://raw.githubusercontent.com/Santhosh595/place-me/main/install.ps1 | iex"
#
# It installs the missing toolchain with winget, clones or updates
# %USERPROFILE%\place-me, builds both halves, creates shortcuts, starts the app,
# and opens it.
[CmdletBinding()]
param(
    [switch]$NoStart,
    [switch]$NoOpen
)

$ErrorActionPreference = "Stop"
$RepoUrl = if ($env:PLACE_ME_REPO_URL) { $env:PLACE_ME_REPO_URL } else { "https://github.com/Santhosh595/place-me.git" }
$Branch = if ($env:PLACE_ME_BRANCH) { $env:PLACE_ME_BRANCH } else { "main" }
$Ref = if ($env:PLACE_ME_REF) { $env:PLACE_ME_REF } else { "" }
$Root = if ($env:PLACE_ME_DIR) { $env:PLACE_ME_DIR } else { Join-Path $env:USERPROFILE "place-me" }
$BackendPort = if ($env:PLACE_ME_PORT) { [int]$env:PLACE_ME_PORT } else { 4000 }
$FrontendPort = if ($env:PORT) { [int]$env:PORT } else { 3000 }
$BackendBind = "127.0.0.1:$BackendPort"
$AppUrl = "http://127.0.0.1:$FrontendPort"
$DataDir = if ($env:PLACE_ME_DATA_DIR) {
    $env:PLACE_ME_DATA_DIR
} else {
    Join-Path $env:LOCALAPPDATA "PlaceMe\data"
}

function Write-Step([string]$Message) {
    Write-Host ""
    Write-Host "==> $Message" -ForegroundColor Cyan
}

function Refresh-Path {
    $machine = [Environment]::GetEnvironmentVariable("Path", "Machine")
    $user = [Environment]::GetEnvironmentVariable("Path", "User")
    $env:Path = "$machine;$user;$env:USERPROFILE\.cargo\bin"
}

function Ensure-Winget {
    if (-not (Get-Command winget -ErrorAction SilentlyContinue)) {
        throw "winget is required. Install App Installer from the Microsoft Store, then rerun this command."
    }
}

function Install-WingetPackage([string]$Id) {
    Ensure-Winget
    Write-Step "Installing $Id"
    & winget install --id $Id -e --source winget --silent --accept-source-agreements --accept-package-agreements --disable-interactivity
    if ($LASTEXITCODE -ne 0) {
        throw "winget could not install $Id (exit $LASTEXITCODE)."
    }
    Refresh-Path
}

function Ensure-Git {
    if (Get-Command git -ErrorAction SilentlyContinue) { return }
    Install-WingetPackage "Git.Git"
    $gitCmd = Join-Path $env:ProgramFiles "Git\cmd"
    if (Test-Path (Join-Path $gitCmd "git.exe")) {
        $env:Path = "$gitCmd;$env:Path"
    }
    if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
        throw "git was installed but is not on PATH. Sign out and rerun, or add Git\cmd to PATH."
    }
}

function Ensure-Node {
    $major = 0
    if (Get-Command node -ErrorAction SilentlyContinue) {
        $raw = (& node --version) -replace "^v", ""
        $major = [int]($raw.Split(".")[0])
    }
    if ($major -lt 20) {
        Install-WingetPackage "OpenJS.NodeJS.LTS"
        $nodeDir = Join-Path $env:ProgramFiles "nodejs"
        if (Test-Path (Join-Path $nodeDir "node.exe")) {
            $env:Path = "$nodeDir;$env:Path"
        }
    }
    if (-not (Get-Command node -ErrorAction SilentlyContinue) -or -not (Get-Command npm -ErrorAction SilentlyContinue)) {
        throw "Node.js 20+ was installed but is not on PATH. Sign out and rerun."
    }
    $raw = (& node --version) -replace "^v", ""
    if ([int]($raw.Split(".")[0]) -lt 20) {
        throw "Node.js 20 or newer is required; found $(& node --version)."
    }
}

function Ensure-Rust {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        Install-WingetPackage "Rustlang.Rustup"
        $cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
        if (Test-Path $cargoBin) {
            $env:Path = "$cargoBin;$env:Path"
        }
    }
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        throw "Rust was installed but cargo is not on PATH. Sign out and rerun."
    }
    $toolchains = & rustup toolchain list
    if (-not ($toolchains | Select-String -SimpleMatch "stable-msvc")) {
        & rustup toolchain install stable-msvc --profile minimal
        if ($LASTEXITCODE -ne 0) { throw "rustup could not install the stable MSVC toolchain." }
    }
    $env:RUSTUP_TOOLCHAIN = "stable-msvc"
}

function Ensure-BuildTools {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
    $installed = $null
    if (Test-Path $vswhere) {
        $installed = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    }
    if ($installed) { return }

    Ensure-Winget
    Write-Step "Installing Visual Studio Build Tools (C++ workload)"
    $override = "--wait --quiet --norestart --nocache --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
    & winget install --id Microsoft.VisualStudio.2022.BuildTools -e --source winget --silent --accept-source-agreements --accept-package-agreements --disable-interactivity --override $override
    if ($LASTEXITCODE -ne 0) {
        throw "winget could not install Visual Studio Build Tools (exit $LASTEXITCODE)."
    }

    if (Test-Path $vswhere) {
        $vsPath = & $vswhere -latest -products * -property installationPath
        $installer = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vs_installer.exe"
        if ($vsPath -and (Test-Path $installer)) {
            Write-Step "Adding the C++ workload to the existing Build Tools install"
            & $installer modify --installPath $vsPath --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended --quiet --wait --norestart
        }
    }

    $installed = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if (-not $installed) {
        throw "Visual Studio C++ tools are still missing. Open Visual Studio Installer and add 'Desktop development with C++', then rerun."
    }
}

function New-PlaceMeShortcut([string]$Path) {
    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut($Path)
    $shortcut.TargetPath = (Get-Command powershell.exe).Source
    $shortcut.Arguments = "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$Root\run.ps1`""
    $shortcut.WorkingDirectory = $Root
    $icon = Join-Path $Root "assets\place-me.ico"
    if (Test-Path $icon) { $shortcut.IconLocation = $icon }
    $shortcut.Description = "Place Me - student career workspace"
    $shortcut.Save()
}

function Test-AppReady {
    try {
        $health = Invoke-WebRequest -UseBasicParsing -Uri "http://$BackendBind/health" -TimeoutSec 2
        $front = Invoke-WebRequest -UseBasicParsing -Uri "$AppUrl/" -TimeoutSec 2
        return ($health.StatusCode -ge 200 -and $health.StatusCode -lt 400 -and
                $front.StatusCode -ge 200 -and $front.StatusCode -lt 400)
    } catch {
        return $false
    }
}

Ensure-Git
Ensure-Node
Ensure-BuildTools
Ensure-Rust

# Resolve the pin: PLACE_ME_REF wins; otherwise the latest release tag
# when reachable, else the branch.
if (-not $Ref) {
    $tagLine = & git ls-remote --tags --sort=-v:refname $RepoUrl "v[0-9]*" 2>$null | Select-Object -First 1
    if ($tagLine) { $Ref = ($tagLine -replace '.*refs/tags/', '' -replace '\^\{\}$', '').Trim() }
    if (-not $Ref) { $Ref = $Branch }
}
Write-Step "Installing Place Me at ref $Ref"

if (Test-Path (Join-Path $Root ".git")) {
    Write-Step "Updating $Root"
    & git -C $Root fetch --prune --tags origin
    if ($Ref -eq $Branch) {
        & git -C $Root pull --ff-only
        if ($LASTEXITCODE -ne 0) {
            throw "Could not fast-forward $Root. Move local changes aside and rerun."
        }
    } else {
        & git -C $Root checkout --quiet $Ref
        if ($LASTEXITCODE -ne 0) { throw "Could not check out $Ref in $Root." }
    }
} elseif (Test-Path $Root) {
    throw "$Root exists but is not a git checkout. Move it aside or set PLACE_ME_DIR."
} else {
    Write-Step "Cloning Place Me into $Root"
    & git clone --branch $Ref $RepoUrl $Root
    if ($LASTEXITCODE -ne 0) {
        & git clone $RepoUrl $Root
        if ($LASTEXITCODE -ne 0) { throw "git clone failed." }
        & git -C $Root checkout --quiet $Ref
        if ($LASTEXITCODE -ne 0) { throw "Could not check out $Ref." }
    }
}

Set-Location $Root
New-Item -ItemType Directory -Force -Path $DataDir | Out-Null

Write-Step "Installing frontend dependencies"
& npm ci
if ($LASTEXITCODE -ne 0) { throw "npm ci failed." }

Write-Step "Building the backend"
& cargo build --release -p place-me-cli
if ($LASTEXITCODE -ne 0) { throw "The backend build failed." }

Write-Step "Building the frontend"
$env:PLACE_ME_API_ORIGIN = "http://$BackendBind"
& npm run build
if ($LASTEXITCODE -ne 0) { throw "The frontend build failed." }

$desktop = [Environment]::GetFolderPath("Desktop")
$startMenu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
New-PlaceMeShortcut (Join-Path $desktop "Place Me.lnk")
New-PlaceMeShortcut (Join-Path $startMenu "Place Me.lnk")

if ($NoStart) {
    Write-Host ""
    Write-Host "Installed. Start it with: $Root\run.ps1"
    exit 0
}

if (Test-AppReady) {
    Write-Host ""
    Write-Host "Place Me is already running at $AppUrl"
    if (-not $NoOpen) { Start-Process $AppUrl }
    exit 0
}

$runScript = Join-Path $Root "run.ps1"
if ($NoOpen) {
    & $runScript -NoOpen
} else {
    & $runScript
}
