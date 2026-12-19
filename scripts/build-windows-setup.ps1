# Build the Modern Custom WebView2 Setup (WindowSplit_<version>_x64-setup.exe)
# wrapping the verified NSIS payload, and optionally copy to Google Drive.
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-windows-setup.ps1 [-PublishGDrive]
param(
    [switch]$PublishGDrive
)

$ErrorActionPreference = 'Stop'
try { [Console]::OutputEncoding = [System.Text.Encoding]::UTF8 } catch {}

$root = Split-Path -Parent $PSScriptRoot
Set-Location -LiteralPath $root

$rootToml = [IO.File]::ReadAllText((Join-Path $root 'Cargo.toml'))
$instToml = [IO.File]::ReadAllText((Join-Path $root 'installer\Cargo.toml'))
$version = [regex]::Match($rootToml, '(?m)^version\s*=\s*"(\d+\.\d+\.\d+)"').Groups[1].Value
$instVersion = [regex]::Match($instToml, '(?m)^version\s*=\s*"(\d+\.\d+\.\d+)"').Groups[1].Value
if (-not $version -or $version -ne $instVersion) {
    throw "Version mismatch: Cargo.toml=$version vs installer/Cargo.toml=$instVersion"
}

$makensis = @(
    (Get-Command makensis -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source),
    "${env:ProgramFiles(x86)}\NSIS\makensis.exe",
    "$env:LOCALAPPDATA\tauri\NSIS\makensis.exe"
) | Where-Object { $_ -and (Test-Path -LiteralPath $_) } | Select-Object -First 1
if (-not $makensis) {
    throw 'makensis.exe not found. Install NSIS 3.'
}

Write-Host "[1/5] Building WindowSplit $version release binary..."
& cargo build --release
if ($LASTEXITCODE -ne 0) { throw 'Main app release build failed' }
$appExe = Get-Item -LiteralPath (Join-Path $root 'target\release\winsplit.exe')
if ($appExe.Length -gt 1600000) {
    throw "Main binary exceeds 1.6 MB budget: $($appExe.Length) bytes"
}

Write-Host "[2/5] Compiling inner NSIS payload..."
$payloadDir = Join-Path $root 'installer\payload'
New-Item -ItemType Directory -Force -Path $payloadDir | Out-Null
$payloadPath = Join-Path $payloadDir 'windowsplit-nsis-payload.exe'
& $makensis /INPUTCHARSET UTF8 /V2 "/DVERSION=$version" "/DOUTFILE=payload\windowsplit-nsis-payload.exe" (Join-Path $root 'installer\winsplit.nsi')
if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $payloadPath)) {
    throw 'Inner NSIS payload build failed'
}
$payloadSha = (Get-FileHash -LiteralPath $payloadPath -Algorithm SHA256).Hash.ToLowerInvariant()
Write-Host "      Inner NSIS SHA-256: $payloadSha"

Write-Host "[3/5] Running Modern Custom Setup unit tests & release build..."
$manifest = Join-Path $root 'installer\Cargo.toml'
$target = Join-Path $root 'installer\target'
$env:WINDOWSPLIT_REQUIRE_PAYLOAD = '1'
try {
    & cargo test --manifest-path $manifest --target-dir $target
    if ($LASTEXITCODE -ne 0) { throw 'Modern installer tests failed' }
    & cargo build --release --manifest-path $manifest --target-dir $target
    if ($LASTEXITCODE -ne 0) { throw 'Modern installer release build failed' }
} finally {
    Remove-Item Env:\WINDOWSPLIT_REQUIRE_PAYLOAD -ErrorAction SilentlyContinue
}

Write-Host "[4/5] Verifying wrapped Modern Custom Setup metadata & embedded digest..."
$compiled = Join-Path $target 'release\windowsplit-setup.exe'
$vi = (Get-Item -LiteralPath $compiled).VersionInfo
if ($vi.FileDescription -ne 'WindowSplit Setup') {
    throw "Unexpected FileDescription: '$($vi.FileDescription)' (expected 'WindowSplit Setup')"
}
if ($vi.ProductName -ne 'WindowSplit') {
    throw "Unexpected ProductName: '$($vi.ProductName)' (expected 'WindowSplit')"
}
if (-not $vi.ProductVersion.StartsWith($version)) {
    throw "Unexpected ProductVersion: '$($vi.ProductVersion)' (expected '$version*')"
}
$rawAscii = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($compiled))
if (-not $rawAscii.Contains($payloadSha)) {
    throw 'Embedded NSIS payload SHA-256 digest not found inside wrapped setup executable'
}

$distDir = Join-Path $root 'dist'
New-Item -ItemType Directory -Force -Path $distDir | Out-Null
$filename = "WindowSplit_${version}_x64-setup.exe"
$output = Join-Path $distDir $filename
$sha = (Get-FileHash -LiteralPath $compiled -Algorithm SHA256).Hash

$stage = Join-Path $distDir ([Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $stage | Out-Null
$candidate = Join-Path $stage $filename
$backup = Join-Path $stage 'previous.bak'
try {
    [IO.File]::Copy($compiled, $candidate)
    if ([IO.File]::Exists($output)) {
        [IO.File]::Replace($candidate, $output, $backup)
    } else {
        [IO.File]::Move($candidate, $output)
    }
    if ((Get-FileHash -LiteralPath $output -Algorithm SHA256).Hash -ne $sha) {
        throw 'Published setup hash mismatch'
    }
    if ([IO.File]::Exists($backup)) { [IO.File]::Delete($backup) }
} finally {
    if ([IO.File]::Exists($candidate)) { [IO.File]::Delete($candidate) }
    if ((Test-Path -LiteralPath $stage) -and ([IO.Directory]::GetFileSystemEntries($stage).Length -eq 0)) {
        [IO.Directory]::Delete($stage)
    }
}

$outItem = Get-Item -LiteralPath $output
Write-Host ("PASS {0} ({1:N2} MB, {2} bytes) | SHA-256 {3}" -f $output, ($outItem.Length / 1MB), $outItem.Length, $sha)

if ($PublishGDrive) {
    Write-Host "[5/5] Copying verified setup to Google Drive (copy-only)..."
    $myDrive = -join ([char[]]@(0xB0B4, 0x0020, 0xB4DC, 0xB77C, 0xC774, 0xBE0C))
    $driveRoot = if (Test-Path -LiteralPath "G:\$myDrive") { "G:\$myDrive" } elseif (Test-Path -LiteralPath 'G:\My Drive') { 'G:\My Drive' } else { throw 'Google Drive root not found' }
    $destDir = Join-Path (Join-Path $driveRoot 'programs') 'WindowSplit'
    New-Item -ItemType Directory -Force -Path $destDir | Out-Null
    $destFile = Join-Path $destDir $filename
    Copy-Item -LiteralPath $output -Destination $destFile -Force
    if ((Get-FileHash -LiteralPath $destFile -Algorithm SHA256).Hash -ne $sha) {
        throw 'Google Drive copy hash mismatch'
    }
    Write-Host "GDRIVE_OK $destFile"
}
