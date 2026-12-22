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

Start-Process "$app\unins000.exe" -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES' -Wait
# The uninstaller runs on from a copy of itself for a moment.
foreach ($i in 1..50) { if (-not (Test-Path "$app\Reze.exe")) { break }; Start-Sleep -Milliseconds 200 }
foreach ($file in "$app\Reze.exe", $link) {
  if (Test-Path $file) { throw "Left after uninstall: $file" }
}
Write-Output 'Installer checks passed'
