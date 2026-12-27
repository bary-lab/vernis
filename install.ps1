<#
.SYNOPSIS
  Vernis verified one-command installer for Windows (x86_64).

.EXAMPLE
  irm https://raw.githubusercontent.com/bary-lab/vernis/main/install.ps1 | iex

.EXAMPLE
  & ([scriptblock]::Create((irm https://raw.githubusercontent.com/bary-lab/vernis/main/install.ps1))) -Lite
#>
[CmdletBinding()]
param(
    [switch]$Lite,
    [string]$Version = $env:VERNIS_VERSION,
    [string]$InstallDir = $env:VERNIS_INSTALL_DIR
)

$ErrorActionPreference = "Stop"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$Repo = "bary-lab/vernis"
$Target = "windows-x86_64"

if ([string]::IsNullOrWhiteSpace($InstallDir)) {
    $InstallDir = Join-Path $env:USERPROFILE ".local\bin"
}

if ([string]::IsNullOrWhiteSpace($Version)) {
    $Release = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" -Headers @{ "User-Agent" = "vernis-installer" }
    $Version = $Release.tag_name
}

if ([string]::IsNullOrWhiteSpace($Version)) {
    throw "Failed to resolve latest Vernis release tag from GitHub."
}

if (-not $Version.StartsWith("v")) {
    $Version = "v$Version"
}

if ($Lite) {
    $Prefix = "vernis-lite"
    $InnerBin = "vernis-lite.exe"
} else {
    $Prefix = "vernis"
    $InnerBin = "vernis.exe"
}

$Archive = "$Prefix-$Version-$Target.zip"
$BaseUrl = "https://github.com/$Repo/releases/download/$Version"
$TmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("vernis-install-" + [System.Guid]::NewGuid().ToString("N"))

New-Item -ItemType Directory -Force -Path $TmpDir | Out-Null

try {
    $ArchivePath = Join-Path $TmpDir $Archive
    $SumsPath = Join-Path $TmpDir "SHA256SUMS.txt"

    Write-Host "Downloading $Archive ($Version · $Target)..."
    Invoke-WebRequest -Uri "$BaseUrl/$Archive" -OutFile $ArchivePath -UseBasicParsing
    Invoke-WebRequest -Uri "$BaseUrl/SHA256SUMS.txt" -OutFile $SumsPath -UseBasicParsing

    $ExpectedSha = $null
    foreach ($Line in Get-Content -Path $SumsPath) {
        if ($Line -match '^\s*([0-9a-fA-F]{64})\s+\*?(.+?)\s*$') {
            if ($Matches[2] -eq $Archive) {
                $ExpectedSha = $Matches[1].ToLowerInvariant()
                break
            }
        }
    }

    if (-not $ExpectedSha) {
        throw "Checksum entry for '$Archive' not found in SHA256SUMS.txt."
    }

    $ActualSha = (Get-FileHash -Path $ArchivePath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($ActualSha -ne $ExpectedSha) {
        throw "SHA-256 mismatch for $Archive (expected $ExpectedSha, got $ActualSha)."
    }
    Write-Host "SHA-256 verified ($ActualSha)."

    $ExtractDir = Join-Path $TmpDir "extract"
    Expand-Archive -Path $ArchivePath -DestinationPath $ExtractDir -Force

    $ExtractedBin = Join-Path $ExtractDir "$Prefix-$Version-$Target\$InnerBin"
    if (-not (Test-Path $ExtractedBin)) {
        throw "Expected binary '$InnerBin' not found inside $Archive."
    }

    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    $DestBin = Join-Path $InstallDir "vernis.exe"
    Copy-Item -Path $ExtractedBin -Destination $DestBin -Force

    Write-Host "Installed to $DestBin"
    & $DestBin --version

    $UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
    if (-not $UserPath -or ($UserPath.Split(';') -notcontains $InstallDir)) {
        Write-Host ""
        Write-Host "Note: $InstallDir is not in your User PATH. Run this once to add it:"
        Write-Host "  [Environment]::SetEnvironmentVariable('Path', ([Environment]::GetEnvironmentVariable('Path', 'User') + ';$InstallDir').Trim(';'), 'User')"
    }
} finally {
    if (Test-Path $TmpDir) {
        Remove-Item -Recurse -Force $TmpDir
    }
}
