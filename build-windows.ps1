# TerraForge Windows Release Builder
# Run in PowerShell on Windows 10/11 with Rust (https://rustup.rs) installed:
#   .\build-windows.ps1

$ErrorActionPreference = "Stop"

Write-Host "Building TerraForge (Release, Windows x64)..." -ForegroundColor Cyan
cargo build --release

$exe = "target\release\terraforge.exe"
if (-Not (Test-Path $exe)) {
    throw "Expected binary not found at $exe"
}

$dist = "dist\TerraForge-Windows-x64"
New-Item -ItemType Directory -Force -Path $dist | Out-Null
Copy-Item $exe "$dist\TerraForge.exe" -Force
Copy-Item "README.md" "$dist\README.md" -Force

$zipPath = "dist\TerraForge-Windows-x64.zip"
if (Test-Path $zipPath) { Remove-Item $zipPath -Force }
Compress-Archive -Path "$dist\*" -DestinationPath $zipPath

Write-Host ""
Write-Host "Success! Standalone Windows binary ready:" -ForegroundColor Green
Write-Host "  Executable: $dist\TerraForge.exe"
Write-Host "  Zip bundle: $zipPath"
