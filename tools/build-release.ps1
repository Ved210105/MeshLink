# MeshLink release packager for Windows 11 (x86_64-pc-windows-msvc, static CRT).
$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$Dist = Join-Path $Root "dist"
New-Item -ItemType Directory -Force -Path $Dist | Out-Null

Push-Location $Root
try {
    Write-Host "=== Building Windows 11 x86_64 release binary (static CRT) ==="
    cargo build --release -p meshlink-agent --target x86_64-pc-windows-msvc
    Copy-Item -Force `
        (Join-Path $Root "target\x86_64-pc-windows-msvc\release\meshlink-agent.exe") `
        (Join-Path $Dist "meshlink-agent-win11-x64.exe")
    Get-Item (Join-Path $Dist "meshlink-agent-win11-x64.exe") | Select-Object FullName, Length
} finally {
    Pop-Location
}
