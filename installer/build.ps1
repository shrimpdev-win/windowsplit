# 릴리스 빌드 후 모던 커스텀 설치 프로그램(dist\WindowSplit_<버전>_x64-setup.exe)을 만든다.
# 사용법: powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1 [-PublishGDrive]
param(
    [switch]$PublishGDrive
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$argsList = @{}
if ($PublishGDrive) { $argsList['PublishGDrive'] = $true }
& (Join-Path $root 'scripts\build-windows-setup.ps1') @argsList
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
