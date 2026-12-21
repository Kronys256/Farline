<#
.SYNOPSIS
    Installs (or removes) a development build of the Farline service. Run it from
    an elevated PowerShell.

.DESCRIPTION
    The service runs as LocalSystem, so its executable must live in a folder that
    only administrators can modify: never run it from the repository's target\
    folder, where any process of the user could replace it. This script copies
    the release build and the WireGuard DLLs to "$env:ProgramFiles\Farline" and
    registers the FarlineManager service.

.EXAMPLE
    cargo build --release -p farline-service
    .\scripts\build-wireguard-deps.ps1
    # then, elevated:
    .\scripts\dev-install.ps1
    .\scripts\dev-install.ps1 -Uninstall
#>
#Requires -RunAsAdministrator
[CmdletBinding()]
param(
    [switch] $Uninstall
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$root = Resolve-Path (Join-Path $PSScriptRoot '..')
$dest = Join-Path $env:ProgramFiles 'Farline'
$exe = Join-Path $dest 'farline-service.exe'

if ($Uninstall) {
    if (Test-Path $exe) {
        & $exe uninstall
        if ($LASTEXITCODE -ne 0) { throw "uninstall failed ($LASTEXITCODE)" }
    }
    Remove-Item -Recurse -Force $dest -ErrorAction SilentlyContinue
    Write-Host "[+] Removed $dest"
    return
}

$build = Join-Path $root 'target\release\farline-service.exe'
$deps = Join-Path $root 'third_party\out\amd64'
foreach ($f in $build, (Join-Path $deps 'tunnel.dll'), (Join-Path $deps 'wireguard.dll')) {
    if (-not (Test-Path $f)) { throw "Missing $f (see the example in Get-Help $PSCommandPath)" }
}

# Stop the previous build so its files can be replaced.
if (Test-Path $exe) {
    & $exe uninstall | Out-Null
}
New-Item -ItemType Directory -Force $dest | Out-Null
Copy-Item $build, (Join-Path $deps 'tunnel.dll'), (Join-Path $deps 'wireguard.dll'), (Join-Path $deps 'wireguard-nt-LICENSE.txt') $dest -Force
& $exe install
if ($LASTEXITCODE -ne 0) { throw "install failed ($LASTEXITCODE)" }
Get-Service FarlineManager | Format-Table -AutoSize Name, Status, StartType
