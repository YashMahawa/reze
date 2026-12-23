# Silent per-user install and uninstall. Changes this user's installed Reze:
# for CI and test machines.
param([Parameter(Mandatory)] [string] $Setup)
$ErrorActionPreference = 'Stop'
$app = Join-Path $env:LOCALAPPDATA 'Programs\Reze'
$link = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Reze.lnk'
if (Test-Path $app) { throw "$app already exists" }

$run = Start-Process (Resolve-Path $Setup) -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/CURRENTUSER' -Wait -PassThru
if ($run.ExitCode -ne 0) { throw "Setup returned $($run.ExitCode)" }
foreach ($file in "$app\Reze.exe", "$app\unins000.exe", "$app\install-kind", $link) {
  if (-not (Test-Path $file)) { throw "Missing after install: $file" }
}
if ((Get-Item "$app\Reze.exe").VersionInfo.ProductName -ne 'Reze') { throw 'Reze.exe has no version details' }
$version = & "$app\Reze.exe" --version | Out-String
if (-not $version.Trim()) { throw 'Reze.exe --version did not answer' }

function Get-UserPath { @([Environment]::GetEnvironmentVariable('Path', 'User') -split ';' | Where-Object { $_ }) }
if ((Get-UserPath) -notcontains "$app\bin") { throw "$app\bin is not on the user PATH" }
# `reze` in a terminal: waits, prints and returns the command's exit code.
$said = & "$app\bin\reze.exe" --version | Out-String
if ($said.Trim() -ne $version.Trim()) { throw "reze --version said '$said'" }
$status = & "$app\bin\reze.exe" agent runtime-status | Out-String
if ($status.Trim() -ne 'ready') { throw "reze agent runtime-status said '$status'" }
& "$app\bin\reze.exe" agent --root $env:TEMP read nothing-here.md | Out-Null
if ($LASTEXITCODE -ne 2) { throw "A refused command returned $LASTEXITCODE" }

Start-Process "$app\unins000.exe" -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES' -Wait
# The uninstaller runs on from a copy of itself for a moment.
foreach ($i in 1..50) { if (-not (Test-Path "$app\Reze.exe")) { break }; Start-Sleep -Milliseconds 200 }
foreach ($file in "$app\Reze.exe", "$app\bin\reze.exe", $link) {
  if (Test-Path $file) { throw "Left after uninstall: $file" }
}
if ((Get-UserPath) -contains "$app\bin") { throw 'Uninstall left Reze on the user PATH' }
Write-Output 'Installer checks passed'
