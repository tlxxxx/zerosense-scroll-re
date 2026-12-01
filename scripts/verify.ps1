param([switch]$Release)
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path $PSScriptRoot -Parent
Set-Location -LiteralPath $projectRoot
$env:PATH = [Environment]::GetEnvironmentVariable('PATH', 'Machine') + ';' + [Environment]::GetEnvironmentVariable('PATH', 'User')
$env:CARGO_HTTP_MULTIPLEXING = 'false'
$logDirectory = Join-Path $projectRoot ('verification-logs/' + (Get-Date -Format 'yyyyMMdd-HHmmss'))
New-Item -ItemType Directory -Path $logDirectory -Force | Out-Null

function Invoke-Check {
    param([string]$Name, [string]$Program, [string[]]$Arguments)
    & $Program @Arguments 2>&1 | Tee-Object -FilePath (Join-Path $logDirectory ($Name + '.log')) | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "$Name failed with exit code $LASTEXITCODE; logs: $logDirectory" }
}

Invoke-Check -Name 'tauri-info' -Program 'npx.cmd' -Arguments @('tauri', 'info')
Invoke-Check -Name 'cargo-check' -Program 'cargo.exe' -Arguments @('check', '--manifest-path', 'src-tauri/Cargo.toml', '--locked')
Invoke-Check -Name 'cargo-test' -Program 'cargo.exe' -Arguments @('test', '--manifest-path', 'src-tauri/Cargo.toml', '--locked')
Invoke-Check -Name 'frontend-test' -Program 'npm.cmd' -Arguments @('test')
Invoke-Check -Name 'frontend-build' -Program 'npm.cmd' -Arguments @('run', 'build')
if ($Release) { Invoke-Check -Name 'release-build' -Program 'npm.cmd' -Arguments @('run', 'tauri', 'build') }
Write-Output "Verification logs: $logDirectory"
