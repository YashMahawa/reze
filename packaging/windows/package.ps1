# The Windows ZIP and setup program from a built reze.exe, for the release
# workflow and for the same checks on every push.
param(
  [Parameter(Mandatory)] [string] $Version,
  [Parameter(Mandatory)] [string] $Exe,
  [Parameter(Mandatory)] [string] $Out
)
$ErrorActionPreference = 'Stop'
$root = Resolve-Path (Join-Path $PSScriptRoot '..\..')
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$dir = Join-Path $Out "Reze-$Version-windows-x64"
Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue
New-Item -ItemType Directory $dir | Out-Null
Copy-Item $Exe (Join-Path $dir 'Reze.exe')
Copy-Item (Join-Path $root 'LICENSE') (Join-Path $dir 'LICENSE.txt')
# Marks a packaged copy: the app takes the shortcut's application id.
[IO.File]::WriteAllText((Join-Path $dir 'install-kind'), 'windows')
# `reze` in terminals (the setup program puts this folder on PATH).
$bin = New-Item -ItemType Directory (Join-Path $dir 'bin')
rustc --edition 2021 -C opt-level=s -C strip=symbols -C target-feature=+crt-static `
  -o (Join-Path $bin 'reze.exe') (Join-Path $PSScriptRoot 'reze-cli.rs')
if ($LASTEXITCODE -ne 0) { throw 'The reze command failed to build' }
Remove-Item (Join-Path $bin '*.pdb') -ErrorAction SilentlyContinue
Compress-Archive -Force -Path (Join-Path $dir '*') -DestinationPath "$dir.zip"

$iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
if (-not (Test-Path $iscc)) { choco install innosetup -y --no-progress | Out-Null }
& $iscc /Q "/DVersion=$Version" "/DSource=$dir" "/O$Out" (Join-Path $PSScriptRoot 'reze.iss')
if ($LASTEXITCODE -ne 0) { throw 'Installer build failed' }
Remove-Item -Recurse -Force $dir
