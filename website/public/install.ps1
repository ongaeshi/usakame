# Usakame (uk) official installer for Windows PowerShell
# Usage:
#   irm https://usakame.ongaeshi.me/install.ps1 | iex
# Optional environment variables:
#   $env:UK_VERSION      Release tag to install (default: v1.0.0; use "latest" for nightly)
#   $env:UK_INSTALL_DIR  Destination directory (default: $env:LOCALAPPDATA\Programs\usakame)

$ErrorActionPreference = "Stop"

try {
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
} catch {
    # Ignore on PowerShell versions where SecurityProtocol is managed automatically
}

$repo = "ongaeshi/usakame"
$version = if ($env:UK_VERSION -and $env:UK_VERSION.Trim() -ne "") { $env:UK_VERSION.Trim() } else { "v1.0.0" }
$installDir = if ($env:UK_INSTALL_DIR -and $env:UK_INSTALL_DIR.Trim() -ne "") {
    $env:UK_INSTALL_DIR.Trim()
} else {
    Join-Path $env:LOCALAPPDATA "Programs\usakame"
}

$asset = "uk-windows-x86_64.zip"
$downloadUrl = "https://github.com/$repo/releases/download/$version/$asset"

$tmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("uk-install-" + [Guid]::NewGuid().ToString("N"))
$zipPath = Join-Path $tmpDir $asset
$extractDir = Join-Path $tmpDir "extract"

try {
    New-Item -ItemType Directory -Force -Path $extractDir | Out-Null

    Write-Host "Downloading Usakame ($version) from:"
    Write-Host "  $downloadUrl"
    Invoke-WebRequest -Uri $downloadUrl -OutFile $zipPath

    Write-Host "Extracting $asset..."
    Expand-Archive -Path $zipPath -DestinationPath $extractDir -Force

    $srcExe = Join-Path $extractDir "uk.exe"
    if (-not (Test-Path $srcExe)) {
        throw "Archive did not contain expected 'uk.exe'."
    }

    New-Item -ItemType Directory -Force -Path $installDir | Out-Null
    $destExe = Join-Path $installDir "uk.exe"
    Copy-Item -Path $srcExe -Destination $destExe -Force

    foreach ($extraFile in @("LICENSE", "THIRD_PARTY_LICENSES.md")) {
        $extraSrc = Join-Path $extractDir $extraFile
        if (Test-Path $extraSrc) {
            Copy-Item -Path $extraSrc -Destination (Join-Path $installDir $extraFile) -Force
        }
    }

    $normalizedTarget = $installDir.TrimEnd('\', '/')

    # Add to User PATH persistently if not already present
    $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
    $userEntries = @()
    if ($userPath) {
        $userEntries = $userPath -split ';' | Where-Object { $_ -and $_.Trim() -ne "" }
    }
    $alreadyInUserPath = $false
    foreach ($entry in $userEntries) {
        if ($entry.Trim().TrimEnd('\', '/').Equals($normalizedTarget, [System.StringComparison]::OrdinalIgnoreCase)) {
            $alreadyInUserPath = $true
            break
        }
    }
    if (-not $alreadyInUserPath) {
        $newUserPath = if ($userEntries.Count -gt 0) {
            ($userEntries + $installDir) -join ';'
        } else {
            $installDir
        }
        [Environment]::SetEnvironmentVariable("Path", $newUserPath, "User")
        Write-Host "Added '$installDir' to your User PATH."
    }

    # Also update current session PATH so `uk` works immediately
    $sessionEntries = @()
    if ($env:Path) {
        $sessionEntries = $env:Path -split ';' | Where-Object { $_ -and $_.Trim() -ne "" }
    }
    $alreadyInSessionPath = $false
    foreach ($entry in $sessionEntries) {
        if ($entry.Trim().TrimEnd('\', '/').Equals($normalizedTarget, [System.StringComparison]::OrdinalIgnoreCase)) {
            $alreadyInSessionPath = $true
            break
        }
    }
    if (-not $alreadyInSessionPath) {
        $env:Path = "$installDir;$env:Path"
    }

    Write-Host ""
    Write-Host "Installed uk.exe to: $destExe"
    try {
        $verOut = & $destExe --version
        if ($verOut) {
            Write-Host "Version: $verOut"
        }
    } catch {
        # Ignore version check errors
    }

    Write-Host ""
    Write-Host "Get started right now in this window:"
    Write-Host "  uk new myapp; cd myapp; uk run"
} finally {
    if (Test-Path $tmpDir) {
        Remove-Item -Recurse -Force $tmpDir -ErrorAction SilentlyContinue
    }
}
