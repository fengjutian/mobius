# Fetches libclang, the parser bindgen reads the FFmpeg headers with.
#
# `ffmpeg-sys-next` generates its Rust bindings from the C headers of FFmpeg
# with bindgen, and bindgen needs `libclang.dll`. The whole LLVM toolchain is
# not needed: the `libclang` package on PyPI carries that one DLL, so this
# script downloads it into `.deps\libclang` and prints the folder to point
# `LIBCLANG_PATH` at.
#
# Usage:
#
#   $dir = pwsh -File tools\fetch-libclang.ps1
#   $env:LIBCLANG_PATH = $dir
#
# A machine that already has LLVM (or the Python `libclang` package) can point
# `LIBCLANG_PATH` at its folder instead and skip the download.

param(
    # Where the package is put. The scratch folder of the tool by default.
    [string]$Destination = '',

    # The version of the libclang package to fetch.
    [string]$Version = '18.1.1'
)

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
if (-not $Destination) {
    $Destination = Join-Path $root '.deps\libclang'
}

function Find-LibClang([string]$Folder) {
    if (-not (Test-Path -LiteralPath $Folder)) {
        return $null
    }
    Get-ChildItem -LiteralPath $Folder -Filter 'libclang.dll' -Recurse -ErrorAction SilentlyContinue |
        Select-Object -First 1
}

$found = Find-LibClang $Destination
if (-not $found) {
    $meta = Invoke-WebRequest -Uri "https://pypi.org/pypi/libclang/$Version/json" -UseBasicParsing |
        Select-Object -ExpandProperty Content |
        ConvertFrom-Json
    $file = $meta.urls | Where-Object { $_.filename -like '*win_amd64.whl' } | Select-Object -First 1
    if (-not $file) {
        throw "libclang $Version has no Windows package on PyPI"
    }
    New-Item -ItemType Directory -Force -Path $Destination | Out-Null
    # Expand-Archive only looks at the extension; a wheel is a zip.
    $zip = Join-Path $Destination "$($file.filename).zip"
    Write-Host "Downloading $($file.url)"
    Invoke-WebRequest -Uri $file.url -OutFile $zip -UseBasicParsing
    Expand-Archive -Path $zip -DestinationPath $Destination -Force
    Remove-Item -LiteralPath $zip -Force
    $found = Find-LibClang $Destination
}

if (-not $found) {
    throw "libclang was not unpacked into $Destination"
}

Write-Output $found.DirectoryName
