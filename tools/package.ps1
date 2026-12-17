# Puts the editor into a folder that somebody else can unpack and run.
#
# The editor is one program: the shaders, the fonts, the themes and the
# translations are all inside the binary. So a package is the binary, the
# FFmpeg DLLs of the video player and their licence, the two programs the
# checks need (the fake language server and the fake debug adapter), and a
# note that says how to point the editor at a real language server, a real
# debugger and the real agent endpoint.
#
# Usage:
#
#   pwsh -File tools\package.ps1                  # build and package
#   pwsh -File tools\package.ps1 -SkipBuild      # package what is already built
#   pwsh -File tools\package.ps1 -Version 0.13.0 # name the package
#
# The package is written into `dist\`. The name of the file says the version
# and the platform, so two packages of two versions do not look the same.

param(
    # Where the package is written.
    [string]$OutputDirectory = '',

    # Do not build; use the programs that are already built.
    [switch]$SkipBuild,

    # The version of the package. The one of the manifest when it is not named.
    [string]$Version = ''
)

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$output = if ($OutputDirectory) {
    $OutputDirectory
} else {
    Join-Path $root 'dist'
}

# The version of the editor, as the manifest of the workspace writes it.
if (-not $Version) {
    $manifest = Get-Content (Join-Path $root 'Cargo.toml') -Raw -Encoding UTF8
    $found = [regex]::Match($manifest, '(?m)^\s*version\s*=\s*"([^"]+)"')
    if (-not $found.Success) {
        throw 'Cargo.toml 里读不出版本号'
    }
    $Version = $found.Groups[1].Value
}
# A tag of the repository says `v0.13.0`; the package says `0.13.0`.
$Version = $Version.TrimStart('v')

# The programs of the package: the editor first, then the two programs the
# checks of the window need.
$programs = @(
    @{ Package = 'mobius-editor'; Binary = 'mobius-editor' },
    @{ Package = 'mobius-lsp'; Binary = 'fake-lsp-server' },
    @{ Package = 'mobius-dap'; Binary = 'fake-dap-adapter' }
)

if (-not $SkipBuild) {
    Push-Location $root
    try {
        foreach ($program in $programs) {
            cargo build --release -p $program.Package --bin $program.Binary
            if ($LASTEXITCODE -ne 0) {
                throw "编译 $($program.Binary) 失败"
            }
        }
    } finally {
        Pop-Location
    }
}

$release = Join-Path $root 'target\release'
$stage = Join-Path $output "mobius-editor-$Version"
if (Test-Path $stage) {
    Remove-Item -Recurse -Force $stage
}
New-Item -ItemType Directory -Force -Path $stage | Out-Null

foreach ($program in $programs) {
    $binary = Join-Path $release "$($program.Binary).exe"
    if (-not (Test-Path $binary)) {
        throw "找不到 $($program.Binary).exe：先编译，或者不要用 -SkipBuild"
    }
    Copy-Item $binary $stage -Force
}

# The video player links the shared build of FFmpeg: the DLLs have to travel
# with the editor, and the license of the LGPL build has to go with them.
if (-not $env:FFMPEG_DIR) {
    throw '没有设置 FFMPEG_DIR：先运行 tools\fetch-ffmpeg.ps1 并设置 FFMPEG_DIR'
}
$ffmpegBin = Join-Path $env:FFMPEG_DIR 'bin'
if (-not (Test-Path -LiteralPath $ffmpegBin)) {
    throw "在 $env:FFMPEG_DIR 里找不到 bin 目录"
}
$ffmpegDlls = Get-ChildItem -LiteralPath $ffmpegBin -Filter '*.dll'
if (-not $ffmpegDlls) {
    throw "在 $ffmpegBin 里找不到 FFmpeg 的 DLL"
}
foreach ($dll in $ffmpegDlls) {
    Copy-Item $dll.FullName $stage -Force
}
$ffmpegLicense = Join-Path $env:FFMPEG_DIR 'LICENSE.txt'
if (Test-Path -LiteralPath $ffmpegLicense) {
    Copy-Item $ffmpegLicense (Join-Path $stage 'FFmpeg-LICENSE.txt') -Force
}

# The note that goes with the program: it says what the editor is and how to
# point it at the things it talks to. A package without it is a program that
# nobody knows how to start.
$note = @"
Möbius Editor（麦比乌斯编辑器） $Version

这是一个自研的原生代码编辑器：窗口、输入和渲染都是自己写的，
通过 ACP（JSON-RPC 2.0 over stdio）接入 Agent 运行时。

## 打开

    mobius-editor.exe                # 打开一个空文档
    mobius-editor.exe 路径\到\文件.rs  # 打开一个文件

## 常用的键

| 键 | 作用 |
|---|---|
| Ctrl+S | 保存当前文件 |
| Ctrl+F | 在文件中查找 |
| Ctrl+Shift+F | 在工程中搜索 |
| Ctrl+Shift+H | 在工程中替换 |
| Ctrl+P | 快速打开文件 |
| Ctrl+Shift+P | 命令面板 |
| Ctrl+, | 设置 |
| Ctrl+C / Ctrl+X / Ctrl+V | 复制 / 剪切 / 粘贴（走 Windows 的系统剪贴板） |
| F12 | 转到定义 |
| F5 / F9 | 调试 |

## 配上语言服务器、调试器和 Agent 端点

语言服务器（补全、诊断、跳转、重命名、格式化）：

    mobius-editor.exe --lsp 路径\到\rust-analyzer.exe 文件.rs

调试适配器：

    mobius-editor.exe --dap 路径\到\debugpy.exe 文件.rs

Agent 端点（ACP）用环境变量指出来：

    set CODEWEAVER_ACP_COMMAND=node
    set CODEWEAVER_ACP_ARGS=路径\到\acp-server.js
    set CODEWEAVER_ACP_CWD=路径\到\工程

## 这个包里还有什么

- fake-lsp-server.exe：假的语言服务器，给检查用，它会说自己会什么。
- fake-dap-adapter.exe：假的调试适配器，给检查用。
- avcodec、avformat 等 DLL：FFmpeg 的共享库，视频解码用它（LGPL，见 FFmpeg-LICENSE.txt）。

## 出了事怎么办

编辑器自己崩了会在 %APPDATA%\CodeWeaver\crash\ 里留下一份报告，
下次启动时状态栏会把报告的位置说出来。没保存的文件在
%APPDATA%\CodeWeaver\hot-exit\ 里，下次启动会放回来。
"@
Set-Content -Path (Join-Path $stage 'README.txt') -Value $note -Encoding UTF8

$zip = Join-Path $output "mobius-editor-$Version-windows-x64.zip"
if (Test-Path $zip) {
    Remove-Item -Force $zip
}
Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip -Force

Write-Output "包在：$zip"
