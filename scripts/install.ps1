<#
.SYNOPSIS
    Install the tokpress CLI on Windows.

.DESCRIPTION
    Downloads the prebuilt release binary for this machine, verifies its SHA-256
    checksum, installs tokpress.exe in a per-user directory and adds that
    directory to the user PATH. It never asks for administrator rights and never
    reads, writes or prints API keys.

    Afterwards run `tokpress setup` once to install the background service and
    point supported AI tools at the local proxy.

.PARAMETER Version
    Release version or tag (default: latest).

.PARAMETER InstallDir
    Install directory (default: %LOCALAPPDATA%\tokpress\bin).

.PARAMETER BaseUrl
    Mirror directory containing the release assets (default: GitHub releases).

.PARAMETER Target
    Override target detection: x86_64-pc-windows-msvc or aarch64-pc-windows-msvc.

.PARAMETER NoVerify
    Skip the SHA-256 checksum (not recommended).

.PARAMETER NoPath
    Do not add InstallDir to the user PATH.

.PARAMETER DryRun
    Print what would be downloaded and installed.

.EXAMPLE
    irm https://raw.githubusercontent.com/foisalislambd/tokpress/main/scripts/install.ps1 | iex

.EXAMPLE
    .\install.ps1 -InstallDir "$HOME\bin" -Version 0.1.0
#>
[CmdletBinding()]
param(
    [string]$Version = $(if ($env:TOKPRESS_VERSION) { $env:TOKPRESS_VERSION } else { "latest" }),
    [string]$InstallDir = $(if ($env:TOKPRESS_INSTALL_DIR) { $env:TOKPRESS_INSTALL_DIR } else { "" }),
    [string]$BaseUrl = $(if ($env:TOKPRESS_DOWNLOAD_BASE_URL) { $env:TOKPRESS_DOWNLOAD_BASE_URL } else { "" }),
    [string]$Target = $(if ($env:TOKPRESS_TARGET) { $env:TOKPRESS_TARGET } else { "" }),
    [switch]$NoVerify,
    [switch]$NoPath,
    [switch]$DryRun,
    [switch]$Help
)

$ErrorActionPreference = "Stop"
$Repo = $(if ($env:TOKPRESS_REPO) { $env:TOKPRESS_REPO } else { "foisalislambd/tokpress" })

function Write-Usage {
    @"
tokpress installer (Windows)

Usage: install.ps1 [options]

Options:
  -Version <value>    Release version or tag, e.g. 0.1.0 or v0.1.0 (default: latest).
  -InstallDir <path>  Install directory (default: %LOCALAPPDATA%\tokpress\bin).
  -BaseUrl <url>      Download from a mirror directory (default: GitHub releases).
  -Target <triple>    Override target detection (advanced).
  -NoVerify           Skip the SHA-256 checksum (not recommended).
  -NoPath             Do not add the install directory to the user PATH.
  -DryRun             Print what would be downloaded and installed.
  -Help               Show this help.

After installing, run `tokpress setup` once.
"@
}

if ($Help) {
    Write-Usage
    exit 0
}

try {
    if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) {
        throw "this installer is for Windows; on Linux/macOS use install.sh"
    }

    if (-not $InstallDir) {
        if ($env:LOCALAPPDATA) {
            $InstallDir = Join-Path $env:LOCALAPPDATA "tokpress\bin"
        } elseif ($HOME) {
            $InstallDir = Join-Path $HOME "bin"
        } else {
            throw "cannot choose an install directory; pass -InstallDir"
        }
    }

    if (-not $Target) {
        $architecture = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture
        switch ($architecture.ToString()) {
            "X64" { $Target = "x86_64-pc-windows-msvc" }
            "Arm64" { $Target = "aarch64-pc-windows-msvc" }
            default { throw "unsupported CPU architecture '$architecture'; use 'cargo install tokpress'" }
        }
    }

    switch ($Target) {
        "x86_64-pc-windows-msvc" { }
        "aarch64-pc-windows-msvc" { }
        "x86_64-unknown-linux-gnu" { throw "this installer is for Windows; use install.sh on Linux" }
        "aarch64-unknown-linux-gnu" { throw "this installer is for Windows; use install.sh on Linux" }
        "x86_64-apple-darwin" { throw "this installer is for Windows; use install.sh on macOS" }
        "aarch64-apple-darwin" { throw "this installer is for Windows; use install.sh on macOS" }
        default { throw "unknown target '$Target'; supported: x86_64-pc-windows-msvc, aarch64-pc-windows-msvc" }
    }

    $asset = "tokpress-$Target.tar.gz"
    $checksumAsset = "$asset.sha256"
    if ($BaseUrl) {
        $BaseUrl = $BaseUrl.TrimEnd("/")
        $archiveUrl = "$BaseUrl/$asset"
        $checksumUrl = "$BaseUrl/$checksumAsset"
    } elseif ($Version -eq "latest") {
        $archiveUrl = "https://github.com/$Repo/releases/latest/download/$asset"
        $checksumUrl = "https://github.com/$Repo/releases/latest/download/$checksumAsset"
    } else {
        $tag = if ($Version.StartsWith("v")) { $Version } else { "v$Version" }
        $archiveUrl = "https://github.com/$Repo/releases/download/$tag/$asset"
        $checksumUrl = "https://github.com/$Repo/releases/download/$tag/$checksumAsset"
    }

    $binaryPath = Join-Path $InstallDir "tokpress.exe"

    if ($DryRun) {
        Write-Host "target:   $Target"
        Write-Host "archive:  $archiveUrl"
        Write-Host "checksum: $checksumUrl"
        Write-Host "install:  $binaryPath"
        exit 0
    }

    $tempDir = Join-Path ([System.IO.Path]::GetTempPath()) ("tokpress-install-" + [Guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Force -Path $tempDir | Out-Null
    try {
        $archivePath = Join-Path $tempDir $asset
        $checksumPath = Join-Path $tempDir $checksumAsset
        Write-Host "Downloading tokpress for $Target..."
        $ProgressPreference = "SilentlyContinue"
        Invoke-WebRequest -Uri $archiveUrl -OutFile $archivePath -UseBasicParsing

        if (-not $NoVerify) {
            Invoke-WebRequest -Uri $checksumUrl -OutFile $checksumPath -UseBasicParsing
            $checksumText = (Get-Content -LiteralPath $checksumPath -Raw).Trim()
            $expected = ($checksumText -split "\s+")[0].ToLowerInvariant()
            if ($expected -notmatch "^[0-9a-f]{64}$") {
                throw "malformed checksum file for $asset"
            }
            $actual = (Get-FileHash -LiteralPath $archivePath -Algorithm SHA256).Hash.ToLowerInvariant()
            if ($expected -ne $actual) {
                throw "checksum verification failed for $asset"
            }
        } else {
            Write-Warning "checksum verification skipped (-NoVerify)"
        }

        $unpackDir = Join-Path $tempDir "unpack"
        New-Item -ItemType Directory -Force -Path $unpackDir | Out-Null
        & tar -xzf $archivePath -C $unpackDir
        if ($LASTEXITCODE -ne 0) {
            throw "could not unpack $asset (tar is required; it ships with Windows 10 and later)"
        }

        $downloadedBinary = Join-Path (Join-Path $unpackDir "tokpress-$Target") "tokpress.exe"
        if (-not (Test-Path -LiteralPath $downloadedBinary -PathType Leaf)) {
            throw "release archive did not contain tokpress-$Target\tokpress.exe"
        }

        New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
        $staged = Join-Path $InstallDir (".tokpress.new." + $PID + ".exe")
        Copy-Item -LiteralPath $downloadedBinary -Destination $staged -Force
        Move-Item -LiteralPath $staged -Destination $binaryPath -Force

        Write-Host "Installed tokpress to $binaryPath"

        if (-not $NoPath) {
            $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
            $entries = @()
            if ($userPath) {
                $entries = $userPath.Split(";", [System.StringSplitOptions]::RemoveEmptyEntries)
            }
            if ($entries -notcontains $InstallDir) {
                $newPath = if ($userPath) { "$userPath;$InstallDir" } else { $InstallDir }
                [Environment]::SetEnvironmentVariable("Path", $newPath, "User")
                Write-Host "Added $InstallDir to the user PATH (open a new terminal to use it)."
            }
        }

        Write-Host "Next step: run 'tokpress setup' to enable the local proxy."
    } finally {
        Remove-Item -LiteralPath $tempDir -Recurse -Force -ErrorAction SilentlyContinue
    }
} catch {
    Write-Error "tokpress: $($_.Exception.Message)"
    exit 1
}
