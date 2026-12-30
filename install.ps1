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

# Bound each metadata lookup, including a stalled API body. Keep archive transfers separate.
function Get-ReleaseMetadata([string]$Url, [switch]$HeadersOnly) {
    Add-Type -AssemblyName System.Net.Http
    $handler = [System.Net.Http.HttpClientHandler]::new()
    $handler.AllowAutoRedirect = $false
    # Framework 4.x has no ConnectTimeout property. The overall limit still applies.
    if ($handler.PSObject.Properties['ConnectTimeout']) {
        $handler.ConnectTimeout = [TimeSpan]::FromSeconds(5)
    }
    $client = [System.Net.Http.HttpClient]::new($handler)
    $response = $null
    try {
        $client.Timeout = [TimeSpan]::FromSeconds(10)
        $client.DefaultRequestHeaders.UserAgent.ParseAdd("pixelpatch-installer")
        $mode = if ($HeadersOnly) { "ResponseHeadersRead" } else { "ResponseContentRead" }
        $response = $client.GetAsync($Url, [System.Net.Http.HttpCompletionOption]$mode).GetAwaiter().GetResult()
        if ($HeadersOnly) {
            return @{ StatusCode = [int]$response.StatusCode; Location = $response.Headers.Location.OriginalString }
        }
        if ([int]$response.StatusCode -eq 200) {
            return ($response.Content.ReadAsStringAsync().GetAwaiter().GetResult() | ConvertFrom-Json)
        }
    } finally {
        if ($response) { $response.Dispose() }
        $client.Dispose()
    }
}

$Dest = Join-Path $InstallDir "pixelpatch.exe"
function Assert-InstallDestination {
    if (Test-Path -LiteralPath $Dest -PathType Container) {
        $Retry = "Cannot install: $Dest is a directory or points to one. Its contents were left intact. Retry the same command with an unused directory."
        $Option = "-InstallDir (Join-Path `$env:LOCALAPPDATA 'PixelPatch alternate bin')"
        if ($Version -ne 'latest' -or $Repo -cne 'wnzai/pixelpatch') {
            throw "$Retry Keep your version and repository options and change only $Option"
        }
        throw "$Retry Example: & ([scriptblock]::Create((irm https://raw.githubusercontent.com/wnzai/pixelpatch/main/install.ps1))) $Option -NoModifyPath"
    }
}
Assert-InstallDestination

if ($Version -eq "latest") {
    $Recovery = "Cannot resolve a stable release. Choose a stable tag from https://github.com/$Repo/releases and retry, for example: & ([scriptblock]::Create((irm https://raw.githubusercontent.com/wnzai/pixelpatch/main/install.ps1))) -Version v0.7.1"
    if ($Repo -cnotmatch '\A[A-Za-z0-9][A-Za-z0-9-]*/(?!\.{1,2}\z)[A-Za-z0-9_.-]+\z') {
        throw $Recovery
    }
    $Stable = '\Av(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\z'
    try {
        $release = Get-ReleaseMetadata "https://api.github.com/repos/$Repo/releases/latest"
        $Tag = $release.tag_name
    } catch {
        $Tag = $null
    }
    if ($Tag -isnot [string] -or $Tag -cnotmatch $Stable) {
        $Releases = "https://github.com/$Repo/releases"
        Write-Host "Latest API unavailable. Checking $Releases/latest"
        try {
            $response = Get-ReleaseMetadata "$Releases/latest" -HeadersOnly
            $location = $response.Location
            $prefix = "$Releases/tag/"
            if ([int]$response.StatusCode -notin 301, 302, 303, 307, 308 -or
                !$location -or !$location.StartsWith($prefix, [StringComparison]::Ordinal)) {
                throw $Recovery
            }
            $Tag = $location.Substring($prefix.Length)
            if ($Tag -cnotmatch $Stable) { throw $Recovery }
        } catch {
            throw $Recovery
        }
    }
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
    # Windows PowerShell 5.1 can try to read an inaccessible console buffer
    # when rendering download progress. Use a child scope even under irm | iex.
    & {
        $ProgressPreference = 'SilentlyContinue'
        Invoke-WebRequest -Uri "$BaseUrl/$Asset" -OutFile $ZipPath
        Invoke-WebRequest -Uri "$BaseUrl/$Asset.sha256" -OutFile $ShaPath
    }

    $ExpectedHash = ((Get-Content $ShaPath -Raw).Trim() -split "\s+")[0].ToLowerInvariant()
    $ActualHash = (Get-FileHash $ZipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($ExpectedHash -ne $ActualHash) {
        throw "SHA-256 verification failed (expected $ExpectedHash, got $ActualHash)"
    }
    Write-Host "SHA-256 verified: $ActualHash"

    $ExtractDir = Join-Path $TmpDir "extracted"
    # Windows PowerShell's Archive module renders progress in its own scope.
    # Extract the verified ZIP into the fresh staging directory without console I/O.
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [System.IO.Compression.ZipFile]::ExtractToDirectory($ZipPath, $ExtractDir)
    $Exe = Get-ChildItem -Path $ExtractDir -Filter "pixelpatch.exe" -Recurse | Select-Object -First 1
    if (-not $Exe) {
        throw "pixelpatch.exe not found inside archive."
    }

    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    Assert-InstallDestination
    # File.Copy treats a last-minute directory as an error, never as a container.
    $AbsoluteDest = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Dest)
    [System.IO.File]::Copy($Exe.FullName, $AbsoluteDest, $true)

    # A relative InstallDir can inherit a separator from its parent directory.
    $Installed = Get-Item -LiteralPath $Dest
    $InstalledVersion = & $Installed.FullName --version
    if ($LASTEXITCODE -ne 0) { throw "Installed binary failed --version check: $Dest" }
    $AbsoluteDir = $Installed.DirectoryName
    $HasPathSeparator = $AbsoluteDir.Contains(";")
    if (-not $NoModifyPath -and -not $HasPathSeparator) {
        $UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
        if (-not $UserPath) { $UserPath = "" }
        $Entries = $UserPath -split ";"
        if ($Entries -notcontains $AbsoluteDir) {
            $NewPath = if ($UserPath -and -not $UserPath.EndsWith(";")) { "$UserPath;$AbsoluteDir" } else { "$UserPath$AbsoluteDir" }
            [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
            Write-Host "Added $AbsoluteDir to your User PATH (open a new terminal to load the change)."
        }
    }

    Write-Host "Installed to $($Installed.FullName)"
    Write-Host $InstalledVersion
    Write-Host ""
    # Inspect PowerShell's actual choice without running a competing command.
    $Current = Get-Command pixelpatch -ErrorAction SilentlyContinue
    # Normalize both sides: a runner or terminal may use an 8.3 path such as RUNNER~1.
    $Resolved = if ($Current -and $Current.CommandType -eq "Application") {
        Get-Item -LiteralPath $Current.Path -ErrorAction SilentlyContinue
    }
    if (-not $HasPathSeparator -and $Resolved -and $Resolved.FullName -ieq $Installed.FullName) {
        Write-Host "Current session: pixelpatch resolves to the installed executable."
        Write-Host "Next steps:"
        Write-Host "  pixelpatch doctor"
        Write-Host "  pixelpatch serve --port 7860"
    } else {
        if ($Current) {
            $Selected = if ($Current.CommandType -eq "Application") { $Current.Path } else { $Current.CommandType }
            Write-Host "Current session: another command takes precedence: $Selected"
        } else {
            Write-Host "Current session: pixelpatch was not found on PATH."
        }
        # Escape apostrophes for literal, copyable PowerShell arguments.
        $QuotedExe = $Installed.FullName.Replace("'", "''")
        $QuotedDir = $AbsoluteDir.Replace("'", "''")
        Write-Host "Use the installed executable directly:"
        Write-Host "  & '$QuotedExe' --version"
        Write-Host "  & '$QuotedExe' doctor"
        Write-Host "  & '$QuotedExe' serve --port 7860"
        Write-Host ""
        if ($HasPathSeparator) {
            Write-Host "Skipped User PATH: a directory containing ';' cannot be one PATH entry. Use the full path above."
        } else {
            Write-Host "To put this directory first for this session only, then check command precedence:"
            Write-Host "  `$env:Path = '$QuotedDir;' + `$env:Path"
            Write-Host "  Get-Command pixelpatch -All"
        }
        if ($NoModifyPath) {
            Write-Host "User PATH was not changed (-NoModifyPath)."
        } elseif (-not $HasPathSeparator) {
            Write-Host "In a new terminal, check Get-Command pixelpatch. Earlier PATH entries can still take precedence."
        }
    }
} finally {
    Remove-Item -Recurse -Force $TmpDir -ErrorAction SilentlyContinue
}
