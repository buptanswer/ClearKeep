$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

$Pkg = Get-Content "$Root\package.json" -Raw -Encoding UTF8 | ConvertFrom-Json
$Version = $Pkg.version

Write-Host "==> Building ClearKeep v$Version (Release)..." -ForegroundColor Cyan
npm run tauri build -- --no-bundle
if ($LASTEXITCODE -ne 0) { throw "Tauri build failed" }

$ExeSrc = "$Root\src-tauri\target\release\clearkeep.exe"
if (-not (Test-Path $ExeSrc)) { throw "Missing release exe: $ExeSrc" }

$OutDir = "$Root\dist-release"
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$ExeDst = "$OutDir\ClearKeep.exe"
Copy-Item -Force $ExeSrc $ExeDst

$ZipDst = "$OutDir\ClearKeep-v$Version-win64-portable.zip"
if (Test-Path $ZipDst) { Remove-Item -Force $ZipDst }
Compress-Archive -Path $ExeDst, "$Root\README.md", "$Root\LICENSE" -DestinationPath $ZipDst -Force

$ExeSizeMb = [Math]::Round((Get-Item $ExeDst).Length / 1MB, 2)
$ZipSizeMb = [Math]::Round((Get-Item $ZipDst).Length / 1MB, 2)
Write-Host "==> Packaged:" -ForegroundColor Green
Write-Host "    $ExeDst ($ExeSizeMb MB)"
Write-Host "    $ZipDst ($ZipSizeMb MB)"
