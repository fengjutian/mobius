# Fetches the FFmpeg development build the editor links against.
#
# The editor decodes video with `ffmpeg-next`, which needs the headers and the
# import libraries of FFmpeg at compile time and the DLLs at run time. This
# script downloads the LGPL shared build of BtbN into `.deps\ffmpeg`, the same
# build the continuous integration uses, and prints the folder to point
# `FFMPEG_DIR` at.
#
# Usage:
#
#   $dir = pwsh -File tools\fetch-ffmpeg.ps1
#   $env:FFMPEG_DIR = $dir
#   $env:PATH = "$dir\bin;$env:PATH"
#
# The import libraries and the headers are the ones of the shared build; the
# DLLs stay next to the executable of the editor in a package.

param(
    # Where the build is put. The scratch folder of the tool by default.
    [string]$Destination = '',

    # The version of FFmpeg to fetch.
    [string]$Version = '9.1'
)

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
if (-not $Destination) {
    $Destination = Join-Path $root '.deps\ffmpeg'
}

$name = "ffmpeg-n$Version-latest-win64-lgpl-shared-$Version"
$folder = Join-Path $Destination $name
$header = Join-Path $folder 'include\libavcodec\avcodec.h'

if (-not (Test-Path -LiteralPath $header)) {
    New-Item -ItemType Directory -Force -Path $Destination | Out-Null
    $zip = Join-Path $Destination "$name.zip"
    $url = "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/latest/$name.zip"
    Write-Host "Downloading $url"
    Invoke-WebRequest -Uri $url -OutFile $zip -UseBasicParsing
    Expand-Archive -Path $zip -DestinationPath $Destination -Force
    Remove-Item -LiteralPath $zip -Force
}

if (-not (Test-Path -LiteralPath $header)) {
    throw "FFmpeg was not unpacked into $folder"
}

Write-Output $folder
