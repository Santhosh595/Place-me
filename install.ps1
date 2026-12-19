# install.ps1 - one-line installer for Place Me on Windows.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -Command "iwr -useb https://raw.githubusercontent.com/Santhosh595/place-me/main/install.ps1 | iex"
#
# It installs the missing toolchain with winget, clones or updates
# %USERPROFILE%\place-me, builds both halves, creates shortcuts, starts the app,
# and opens it.
#
# When the pinned ref is a release tag, the matching prebuilt backend binary
# is downloaded and checksum-verified first (see Try-DownloadBinary); the
# Rust toolchain + VS C++ build tools are only installed when no verified
# binary is available. PLACE_ME_NO_BINARY=1 forces building from source.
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
    # One calm line in the console; the browser page carries the detail.
    # (Output still lands in install.log via Invoke-Logged / the emits.)
    Write-Host "==> $Message" -ForegroundColor Cyan
}

function Write-InstallPointer {
    # After the page opens, tell the CMD user where to look — once.
    if ($script:ProgressUrl) {
        Write-Host ""
        Write-Host "  Watch the progress page in your browser: $script:ProgressUrl" -ForegroundColor DarkGray
        Write-Host "  This window can stay open in the background — Place Me will open here when ready." -ForegroundColor DarkGray
        Write-Host ""
    }
}

# --- live progress page (mirrors install.sh) ------------------------------
# The real frontend doesn't exist until the end, so a tiny stdlib server
# (scripts/install-progress-server.mjs — node is guaranteed early on
# Windows, unlike Unix) serves an animated page from second zero. This
# script writes install-progress.json atomically (tmp + move, same pattern
# as update-progress.json) and tees build output into install.log; the page
# polls both every 1.5s. No node/browser/display -> silent no-op, terminal
# stays the source of truth, exactly like the Unix installer.
$ProgressFile = Join-Path $DataDir "install-progress.json"
$InstallLog = Join-Path $DataDir "install.log"
$ProgressServer = $null
$ProgressUrl = ""
$InstallRunId = "install-" + (Get-Date -Format "yyyyMMddHHmmss") + "-" + $PID
$InstallStartedAt = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
$InstallPhase = "starting"
$InstallPct = 0.01
$InstallStep = 0
$InstallSteps = @(
    "System tools (git, compiler)",
    "Node.js",
    "Rust toolchain",
    "Downloading Place Me",
    "Frontend dependencies",
    "Building the backend",
    "Building the frontend",
    "Starting Place Me"
)

function ConvertTo-JsonSafe([string]$Text) {
    if ($null -eq $Text) { return "" }
    $clean = (($Text -replace '["`r`n`t]', ' ') -replace '\s+', ' ').Trim()
    if ($clean.Length -gt 300) { $clean = $clean.Substring(0, 300) }
    return $clean
}

function Emit-InstallProgress {
    param(
        [string]$State, [string]$Phase, [double]$Pct, [int]$StepIndex,
        [string]$Message, [string]$Detail = "", [string]$ErrorText = "", [string]$AppUrl = ""
    )
    $script:InstallPhase = $Phase
    $script:InstallPct = $Pct
    $script:InstallStep = $StepIndex
    $finished = ""
    if ($State -eq "done" -or $State -eq "failed") {
        $finished = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    }
    $payload = [ordered]@{
        runId = $InstallRunId
        state = $State
        phase = $Phase
        pct = $Pct
        stepIndex = $StepIndex
        steps = $InstallSteps
        message = ConvertTo-JsonSafe $Message
        detail = ConvertTo-JsonSafe $Detail
        error = ConvertTo-JsonSafe $ErrorText
        startedAt = $InstallStartedAt
        finishedAt = $finished
        appUrl = $AppUrl
    }
    $tmp = "$ProgressFile.tmp.$PID"
    try {
        ($payload | ConvertTo-Json -Compress) | Set-Content -Path $tmp -Encoding UTF8 -NoNewline
        Move-Item -Force $tmp $ProgressFile
    } catch {
        # Progress is cosmetic; never let it fail the install.
    }
}

function Invoke-Logged {
    # Runs a native command, teeing its output into the install log the
    # progress page tails. The console stays quiet when the page is open
    # (the browser is the UI — the CMD window is just the launcher); it
    # only mirrors output when there is no page to watch, or when the
    # user passed -Verbose. Returns $LASTEXITCODE like the raw call.
    param([Parameter(ValueFromRemainingArguments = $true)][string[]]$CommandLine)
    $line = ($CommandLine -join ' ')
    try { Add-Content -Path $InstallLog -Value "`n==> $line" -Encoding UTF8 } catch {}
    $mirror = $false
    if (-not $script:ProgressUrl) { $mirror = $true }
    if ($PSBoundParameters.ContainsKey('Verbose') -and $VerbosePreference -ne 'SilentlyContinue') { $mirror = $true }
    if ($env:PLACE_ME_INSTALL_VERBOSE) { $mirror = $true }
    # $ErrorActionPreference is "Stop" script-wide. With stderr redirected
    # into the pipeline, a native command's progress output (e.g. git
    # clone's "Cloning into...") becomes a terminating NativeCommandError
    # and kills the command mid-run — diagnosed from the release verify
    # job logs, where the same clone succeeds outside Invoke-Logged.
    # Drop to Continue for the call and rely on $LASTEXITCODE, as before.
    $previousPreference = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    # Capture first, emit after: with the native command piped straight
    # into Tee-Object/Add-Content, $LASTEXITCODE did not reliably hold the
    # native exit code on the Windows runner (successful git clones
    # reported failure, and the fallback then deleted a good clone).
    # Running unpiped and recording the code immediately is deterministic.
    $output = & $CommandLine[0] $CommandLine[1..($CommandLine.Count - 1)] 2>&1
    $rc = $LASTEXITCODE
    $ErrorActionPreference = $previousPreference
    if ($mirror) {
        # Mirror to the console with Write-Host, never by emitting pipeline
        # output: anything a function writes to its output stream is captured
        # by the caller's assignment ($rc = Invoke-Logged ...), polluting
        # the exit code into an array that is always -ne 0. That bug made
        # every logged command report failure whenever the progress page
        # was absent (headless/CI), including successful git clones.
        foreach ($l in $output) { Write-Host $l }
        if ($output) { $output | Add-Content -Path $InstallLog -Encoding UTF8 }
    } elseif ($output) {
        $output | Add-Content -Path $InstallLog -Encoding UTF8
    }
    return $rc
}

function Stop-ProgressServer {
    if ($script:ProgressServer) {
        try { Stop-Process -Id $script:ProgressServer.Id -Force -ErrorAction SilentlyContinue } catch {}
        $script:ProgressServer = $null
    }
}

function Start-ProgressPage {
    if ($NoOpen) { return }
    $scriptFile = $null
    $mjs = Join-Path $Root "scripts\install-progress-server.mjs"
    if (Test-Path $mjs) { $scriptFile = $mjs }
    else {
        $scriptFile = Join-Path $DataDir "install-progress-server.mjs"
        if (-not (Test-Path $scriptFile)) {
            try {
                Invoke-WebRequest -UseBasicParsing -Uri "https://raw.githubusercontent.com/Santhosh595/place-me/main/scripts/install-progress-server.mjs" -OutFile $scriptFile -TimeoutSec 30
            } catch { return }
        }
    }
    if (-not (Test-Path $scriptFile)) { return }
    if (-not (Get-Command node -ErrorAction SilentlyContinue)) { return }

    $preferred = if ($env:PLACE_ME_PROGRESS_PORT) { [int]$env:PLACE_ME_PROGRESS_PORT } else { 3099 }
    $serverOut = Join-Path $DataDir "install-progress-server.out"
    $serverErr = Join-Path $DataDir "install-progress-server.err"
    try {
        $script:ProgressServer = Start-Process -FilePath "node" `
            -ArgumentList @("`"$scriptFile`"", "--progress", "`"$ProgressFile`"", "--log", "`"$InstallLog`"", "--port", "$preferred") `
            -RedirectStandardOutput $serverOut -RedirectStandardError $serverErr -WindowStyle Hidden -PassThru
    } catch { return }
    if (-not $script:ProgressServer) { return }

    for ($i = 0; $i -lt 20; $i++) {
        Start-Sleep -Milliseconds 250
        if (Test-Path $serverOut) {
            $first = (Get-Content $serverOut -TotalCount 1 -ErrorAction SilentlyContinue)
            if ($first) { $script:ProgressUrl = $first.Trim(); break }
        }
        if ($script:ProgressServer.HasExited) { return }
    }
    if (-not $script:ProgressUrl) { return }
    try { Start-Process $script:ProgressUrl } catch {}
}

function Complete-InstallProgress {
    # Success must NOT kill the server here: the page redirects to the app
    # ~1.2s after the done state and the server self-exits after its grace
    # window. Killing it now would blank the handoff.
    param([string]$AppUrl = "")
    Emit-InstallProgress -State "done" -Phase "done" -Pct 1 -StepIndex 7 `
        -Message "Place Me is installed and running." -AppUrl $AppUrl
}

function Fail-InstallProgress {
    param([string]$Reason)
    Emit-InstallProgress -State "failed" -Phase $script:InstallPhase -Pct $script:InstallPct -StepIndex $script:InstallStep `
        -Message "Install failed" -Detail "See the log tail below — re-running the install command is safe." -ErrorText $Reason
    Stop-ProgressServer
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

function Resolve-Ref {
    # PLACE_ME_REF wins; otherwise the latest release tag when reachable,
    # else the branch. Idempotent.
    if ($script:Ref) { return }
    try {
        $tagLine = & git ls-remote --tags --sort=-v:refname $RepoUrl "v[0-9]*" 2>$null | Select-Object -First 1
        if ($tagLine) { $script:Ref = ($tagLine -replace '.*refs/tags/', '' -replace '\^\{\}$', '').Trim() }
    } catch {}
    if (-not $script:Ref) { $script:Ref = $Branch }
}

function Download-VerifiedAsset([string]$Asset, [string]$DestName) {
    # Downloads one named release asset for $Ref and verifies it against
    # the release SHA256SUMS before trusting it. Any failure returns
    # $null and the caller builds from source instead; nothing throws.
    # Returns the staged path (under $DataDir) on success.
    if ($env:PLACE_ME_NO_BINARY -eq "1") { return $null }
    if ($script:Ref -notmatch '^v[0-9]') { return $null }
    if ($RepoUrl -notmatch 'github\.com') { return $null }
    $base = ($RepoUrl -replace '\.git$', '') -replace '^git@github\.com:', 'https://github.com/'
    $tmp = Join-Path $env:TEMP ("place-me-download-" + [guid]::NewGuid().ToString("N"))
    try {
        New-Item -ItemType Directory -Force -Path $tmp | Out-Null
        Write-Step "Downloading $Asset for $script:Ref"
        Invoke-WebRequest -UseBasicParsing -Uri "$base/releases/download/$script:Ref/$Asset" -OutFile (Join-Path $tmp $Asset) -TimeoutSec 900
        Invoke-WebRequest -UseBasicParsing -Uri "$base/releases/download/$script:Ref/SHA256SUMS" -OutFile (Join-Path $tmp "SHA256SUMS") -TimeoutSec 60
        $line = Get-Content (Join-Path $tmp "SHA256SUMS") | Where-Object { $_ -match [regex]::Escape($Asset) } | Select-Object -First 1
        if (-not $line) { return $null }
        $expected = (($line.Trim() -split '\s+')[0]).ToLower()
        $actual = (Get-FileHash -Algorithm SHA256 (Join-Path $tmp $Asset)).Hash.ToLower()
        if ($actual -ne $expected) {
            Write-Warning "Prebuilt $Asset checksum mismatch — refusing it and building from source."
            return $null
        }
        $staged = Join-Path $DataDir $DestName
        Copy-Item (Join-Path $tmp $Asset) $staged -Force
        return $staged
    } catch {
        return $null
    } finally {
        Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
    }
}

function Try-DownloadBinary {
    # Prebuilt backend binary for this platform; $null = build from source.
    if ($env:PROCESSOR_ARCHITECTURE -ne "AMD64") { return $null }
    return Download-VerifiedAsset "place-me-windows-x86_64.exe" "place-me-binary.exe"
}

function Try-DownloadFrontend {
    # Prebuilt frontend bundle (platform-independent tarball); $null =
    # build from source. Extracted by the caller into .next-standalone.
    return Download-VerifiedAsset "place-me-frontend.tar.gz" "place-me-frontend.tar.gz"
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

# The progress page opens NOW — before git/node/rust — so the long first
# install is never a silent terminal. Silent no-op without node/browser.
New-Item -ItemType Directory -Force -Path $DataDir | Out-Null
try { New-Item -ItemType File -Force -Path $InstallLog | Out-Null } catch {}
Emit-InstallProgress -State "running" -Phase "starting" -Pct 0.01 -StepIndex 0 `
    -Message "Starting the installer…" -Detail "Place Me will appear here while it installs — this page updates itself."
Start-ProgressPage
Write-InstallPointer

Emit-InstallProgress -State "running" -Phase "tools" -Pct 0.05 -StepIndex 0 `
    -Message "Checking system tools…" -Detail "git is always needed. VS C++ build tools + Rust are only needed when no verified prebuilt backend is available."
Ensure-Git
# Fast path first: resolve the tag and try the checksum-verified prebuilt
# backend before installing Rust or the C++ workload. Any failure falls
# back to the from-source path below.
Resolve-Ref
$BackendBinary = Try-DownloadBinary
if ($BackendBinary) {
    Write-Step "Using the prebuilt backend for $Ref (checksum verified) — skipping the Rust toolchain and VS C++ build tools"
} else {
    Write-Warning "No verified prebuilt backend for $Ref on this platform; building from source instead."
}
# Frontend bundle is independent of the backend binary: try it either way.
# Node is still needed to RUN the bundle, just not npm ci / next build.
$FrontendBundle = Try-DownloadFrontend
if ($FrontendBundle) {
    Write-Step "Using the prebuilt frontend bundle for $Ref (checksum verified) — skipping npm ci and the frontend build"
} else {
    Write-Warning "No verified prebuilt frontend bundle for $Ref; building the frontend from source instead."
}
Emit-InstallProgress -State "running" -Phase "node" -Pct 0.12 -StepIndex 1 `
    -Message "Installing Node.js…" -Detail "Needed to build the frontend. Skipped if already present."
Ensure-Node
if (-not $BackendBinary) {
    Emit-InstallProgress -State "running" -Phase "tools" -Pct 0.16 -StepIndex 1 `
        -Message "Checking build tools…" -Detail "The C++ workload compiles the backend's native parts."
    Ensure-BuildTools
    Emit-InstallProgress -State "running" -Phase "rust" -Pct 0.20 -StepIndex 2 `
        -Message "Installing the Rust toolchain…" -Detail "Needed to build the backend. Skipped if cargo is present."
    Ensure-Rust
}

Write-Step "Installing Place Me at ref $Ref"
Emit-InstallProgress -State "running" -Phase "download" -Pct 0.30 -StepIndex 3 `
    -Message "Downloading Place Me ($Ref)…" -Detail "Cloning the repository — on a slow connection this is the visible part."

if (Test-Path (Join-Path $Root ".git")) {
    Write-Step "Updating $Root"
    $rc = Invoke-Logged -- git -C $Root fetch --prune --tags origin
    if ($rc -ne 0) { throw "Could not fetch updates for $Root. Check the connection and rerun." }
    if ($Ref -eq $Branch) {
        $rc = Invoke-Logged -- git -C $Root pull --ff-only
        if ($rc -ne 0) {
            throw "Could not fast-forward $Root. Move local changes aside and rerun."
        }
    } else {
        $rc = Invoke-Logged -- git -C $Root checkout $Ref
        if ($rc -ne 0) { throw "Could not check out $Ref in $Root." }
    }
} elseif (Test-Path $Root) {
    throw "$Root exists but is not a git checkout. Move it aside or set PLACE_ME_DIR."
} else {
    Write-Step "Cloning Place Me into $Root"
    $rc = Invoke-Logged -- git clone --branch $Ref $RepoUrl $Root
    if ($rc -ne 0) {
        # A failed first clone may leave a partial directory behind, which
        # would make the fallback clone fail with "already exists".
        if (Test-Path $Root) { Remove-Item $Root -Recurse -Force -ErrorAction SilentlyContinue }
        $rc = Invoke-Logged -- git clone $RepoUrl $Root
        if ($rc -ne 0) { throw "git clone failed." }
        $rc = Invoke-Logged -- git -C $Root checkout $Ref
        if ($rc -ne 0) { throw "Could not check out $Ref." }
    }
}

Set-Location $Root
New-Item -ItemType Directory -Force -Path $DataDir | Out-Null

# Extract the prebuilt frontend bundle (if staged) into .next-standalone.
# run.ps1 prefers a fresh source build (.next\BUILD_ID) over the bundle, so
# remove any stale .next here — otherwise an old build would shadow the
# bundle this install just verified. Extraction failure falls back to a
# source build below. Windows ships bsdtar as tar.exe, which reads .gz.
if ($FrontendBundle -and (Test-Path $FrontendBundle)) {
    Write-Step "Installing the prebuilt frontend bundle"
    Remove-Item ".next-standalone" -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item ".next" -Recurse -Force -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Force -Path ".next-standalone" | Out-Null
    & tar -xzf $FrontendBundle -C ".next-standalone" 2>&1 | Out-Null
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path ".next-standalone\server.js")) {
        Write-Warning "Prebuilt frontend bundle could not be extracted — building the frontend from source instead."
        $FrontendBundle = $null
        Remove-Item ".next-standalone" -Recurse -Force -ErrorAction SilentlyContinue
    }
}

if ($FrontendBundle) {
    Emit-InstallProgress -State "running" -Phase "deps" -Pct 0.45 -StepIndex 4 `
        -Message "Installing the prebuilt frontend…" -Detail "Checksum-verified bundle from the $Ref release — no npm install or frontend build needed."
} else {
    Write-Step "Installing frontend dependencies"
    Emit-InstallProgress -State "running" -Phase "deps" -Pct 0.45 -StepIndex 4 `
        -Message "Installing frontend dependencies…" -Detail "npm is fetching the packages the UI needs."
    $rc = Invoke-Logged -- npm ci
    if ($rc -ne 0) { throw "npm ci failed." }
}

if ($BackendBinary -and (Test-Path $BackendBinary)) {
    Write-Step "Installing the prebuilt backend"
    Emit-InstallProgress -State "running" -Phase "build-backend" -Pct 0.55 -StepIndex 5 `
        -Message "Installing the prebuilt backend…" -Detail "Checksum-verified download from the $Ref release — no Rust build needed."
    New-Item -ItemType Directory -Force -Path "target\release" | Out-Null
    Copy-Item $BackendBinary "target\release\place-me.exe" -Force
} else {
    Write-Step "Building the backend"
    Emit-InstallProgress -State "running" -Phase "build-backend" -Pct 0.55 -StepIndex 5 `
        -Message "Building the backend…" -Detail "This is the slow part of a first install (several minutes). The log tail below shows it working."
    $rc = Invoke-Logged -- cargo build --release -p place-me-cli
    if ($rc -ne 0) { throw "The backend build failed." }
}

if ($FrontendBundle) {
    Emit-InstallProgress -State "running" -Phase "build-frontend" -Pct 0.75 -StepIndex 6 `
        -Message "Prebuilt frontend ready." -Detail "Bundle extracted — run.ps1 will serve it with Node directly."
} else {
    Write-Step "Building the frontend"
    Emit-InstallProgress -State "running" -Phase "build-frontend" -Pct 0.75 -StepIndex 6 `
        -Message "Building the frontend…" -Detail "Compiling the web app the browser will show."
    $env:PLACE_ME_API_ORIGIN = "http://$BackendBind"
    $rc = Invoke-Logged -- npm run build
    if ($rc -ne 0) { throw "The frontend build failed." }
}

$desktop = [Environment]::GetFolderPath("Desktop")
$startMenu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
New-PlaceMeShortcut (Join-Path $desktop "Place Me.lnk")
New-PlaceMeShortcut (Join-Path $startMenu "Place Me.lnk")

if ($NoStart) {
    Emit-InstallProgress -State "done" -Phase "done" -Pct 1 -StepIndex 7 `
        -Message "Installed (not started)." -Detail "Start it with: $Root\run.ps1"
    Write-Host ""
    Write-Host "Installed. Start it with: $Root\run.ps1"
    exit 0
}

if (Test-AppReady) {
    Complete-InstallProgress -AppUrl $AppUrl
    Write-Host ""
    Write-Host "Place Me is already running at $AppUrl"
    if (-not $NoOpen) { Start-Process $AppUrl }
    exit 0
}

Emit-InstallProgress -State "running" -Phase "start" -Pct 0.85 -StepIndex 7 `
    -Message "Starting Place Me…" -Detail "Launching the backend and frontend." -AppUrl $AppUrl
$runScript = Join-Path $Root "run.ps1"
if ($NoOpen) {
    & $runScript -NoOpen
} else {
    & $runScript
}

if (Test-AppReady) {
    Complete-InstallProgress -AppUrl $AppUrl
} else {
    throw "Place Me did not become ready at $AppUrl. See the logs in $DataDir."
}
