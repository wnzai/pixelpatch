# PixelPatch installer for Windows (x86_64)
# Note: Prebuilt community binaries are unsigned and verified via SHA-256 checksums.
# Fallback if preferred: cargo install --git https://github.com/wnzai/pixelpatch

param(
    [string]$Version = "latest",
    [string]$InstallDir = "$env:LOCALAPPDATA\Programs\PixelPatch\bin",
    [string]$Repo = "wnzai/pixelpatch",
    [switch]$NoModifyPath
)

$ErrorActionPreference = "Stop"

if ([Environment]::Is64BitOperatingSystem -eq $false) {
    throw "Prebuilt Windows binaries require 64-bit Windows (x86_64). Build from source with: cargo install --git https://github.com/$Repo"
}

if ($Version -eq "latest") {
    $release = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" -Headers @{ "User-Agent" = "pixelpatch-installer" }
    $Tag = $release.tag_name
} elseif ($Version.StartsWith("v")) {
    $Tag = $Version
} else {
    $Tag = "v$Version"
}

$Target = "x86_64-pc-windows-msvc"
$Asset = "pixelpatch-$Tag-$Target.zip"
$BaseUrl = "https://github.com/$Repo/releases/download/$Tag"

$TmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("pixelpatch-install-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $TmpDir | Out-Null

try {
    $ZipPath = Join-Path $TmpDir $Asset
    $ShaPath = Join-Path $TmpDir "$Asset.sha256"

    Write-Host "Downloading PixelPatch $Tag ($Target)..."
    Invoke-WebRequest -Uri "$BaseUrl/$Asset" -OutFile $ZipPath
    Invoke-WebRequest -Uri "$BaseUrl/$Asset.sha256" -OutFile $ShaPath

    $ExpectedHash = ((Get-Content $ShaPath -Raw).Trim() -split "\s+")[0].ToLowerInvariant()
    $ActualHash = (Get-FileHash $ZipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($ExpectedHash -ne $ActualHash) {
        throw "SHA-256 verification failed (expected $ExpectedHash, got $ActualHash)"
    }
    Write-Host "SHA-256 verified: $ActualHash"

    $ExtractDir = Join-Path $TmpDir "extracted"
    Expand-Archive -Path $ZipPath -DestinationPath $ExtractDir -Force
    $Exe = Get-ChildItem -Path $ExtractDir -Filter "pixelpatch.exe" -Recurse | Select-Object -First 1
    if (-not $Exe) {
        throw "pixelpatch.exe not found inside archive."
    }

    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    $Dest = Join-Path $InstallDir "pixelpatch.exe"
    Copy-Item -Path $Exe.FullName -Destination $Dest -Force

    if (-not $NoModifyPath) {
        $UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
        if (-not $UserPath) { $UserPath = "" }
        $Entries = $UserPath -split ";" | Where-Object { $_ -ne "" }
        if ($Entries -notcontains $InstallDir) {
            $NewPath = ($Entries + $InstallDir) -join ";"
            [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
            Write-Host "Added $InstallDir to your User PATH (open a new terminal to use 'pixelpatch')."
        }
    }

    Write-Host "Installed to $Dest"
    & $Dest --version
    Write-Host ""
    Write-Host "Next steps:"
    Write-Host "  pixelpatch doctor"
    Write-Host "  pixelpatch serve --port 7860"
} finally {
    Remove-Item -Recurse -Force $TmpDir -ErrorAction SilentlyContinue
}
