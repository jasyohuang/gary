$ErrorActionPreference = 'Stop'

$Repo = 'jasyohuang/gary'
$Version = if ($env:GARY_VERSION) { $env:GARY_VERSION } else { 'latest' }

$Arch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture
if ($Arch -ne [System.Runtime.InteropServices.Architecture]::X64 -and $Arch -ne [System.Runtime.InteropServices.Architecture]::Arm64) {
    throw "Unsupported Windows architecture '$Arch' (supported: X64)"
}
if ($Arch -eq [System.Runtime.InteropServices.Architecture]::Arm64) {
    Write-Warning "Windows Arm64 native archive is not published separately; using x86_64 build under emulation."
}

$Asset = 'gary-windows-x86_64.zip'
if ($Version -eq 'latest') {
    $Url = "https://github.com/$Repo/releases/latest/download/$Asset"
} else {
    $Url = "https://github.com/$Repo/releases/download/$Version/$Asset"
}

$TmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("gary-install-" + [System.Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $TmpDir | Out-Null

try {
    $ArchivePath = Join-Path $TmpDir $Asset
    Write-Host "Downloading $Asset ($Version)..."
    try {
        Invoke-WebRequest -Uri $Url -OutFile $ArchivePath -UseBasicParsing
    } catch {
        throw "Failed to download $Url. Check available releases at: https://github.com/$Repo/releases`n$_"
    }

    Expand-Archive -Path $ArchivePath -DestinationPath $TmpDir -Force
    $GaryExe = Join-Path $TmpDir 'gary.exe'
    if (-not (Test-Path $GaryExe)) {
        throw "Release archive did not contain 'gary.exe'"
    }

    & $GaryExe install --add-to-path @args
    if ($LASTEXITCODE -ne 0) {
        exit $LASTEXITCODE
    }
} finally {
    if (Test-Path $TmpDir) {
        Remove-Item -Recurse -Force $TmpDir
    }
}
