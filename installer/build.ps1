# 릴리스 빌드 후 설치 프로그램(dist\WindowSplit-Setup-<버전>.exe)을 만든다.
# 사용법: powershell -ExecutionPolicy Bypass -File installer\build.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root

$makensis = @(
    (Get-Command makensis -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source),
    "${env:ProgramFiles(x86)}\NSIS\makensis.exe",
    "$env:LOCALAPPDATA\tauri\NSIS\makensis.exe"
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $makensis) { throw 'makensis.exe를 찾을 수 없습니다. NSIS 3을 설치하세요.' }

$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value

cargo build --release
if ($LASTEXITCODE -ne 0) { throw '빌드 실패' }

New-Item -ItemType Directory -Force dist | Out-Null
& $makensis /INPUTCHARSET UTF8 /V2 "/DVERSION=$version" installer\winsplit.nsi
if ($LASTEXITCODE -ne 0) { throw '설치 프로그램 생성 실패' }
Get-Item "dist\WindowSplit-Setup-$version.exe" | Select-Object FullName, @{ n = 'MB'; e = { [Math]::Round($_.Length / 1MB, 2) } }
