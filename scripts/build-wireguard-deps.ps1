<#
.SYNOPSIS
    Builds tunnel.dll and fetches wireguard.dll from pinned upstream sources.

.DESCRIPTION
    - Clones wireguard-windows at tag v1.1.1 and checks the exact commit.
    - Runs its embeddable-dll-service\build.bat. On first run the upstream
      build.bat downloads its own toolchain (Go, llvm-mingw, ...) and
      wireguard-nt-1.1.zip, each verified against a SHA-256 pinned upstream.
    - Copies tunnel.dll, wireguard.dll (unmodified) and the WireGuardNT license
      to third_party\out\<arch>, and writes SHA256SUMS.

    No administrator rights are needed. Nothing here is committed: outputs are
    ignored by git.
#>
[CmdletBinding()]
param(
    [ValidateSet('amd64', 'arm64')]
    [string[]] $Arch = @('amd64'),
    [string] $OutDir = (Join-Path $PSScriptRoot '..\third_party\out')
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$Repo = 'https://github.com/WireGuard/wireguard-windows.git'
$Tag = 'v1.1.1'
$Commit = 'f0605c3e3dcc5ff801e19158fd6255378b99e17c'

$cache = Join-Path $PSScriptRoot '..\third_party\.cache'
$src = Join-Path $cache 'wireguard-windows'
New-Item -ItemType Directory -Force $cache | Out-Null

if (-not (Test-Path (Join-Path $src '.git'))) {
    # Not `git clone`: it refuses a directory that is not empty, and the release
    # workflow restores the cached toolchains (.deps) there first.
    Write-Host "[+] Fetching wireguard-windows $Tag"
    git init --quiet $src
    git -C $src fetch --quiet --depth 1 $Repo "refs/tags/$Tag"
    if ($LASTEXITCODE -ne 0) { throw 'git fetch failed' }
    git -C $src -c advice.detachedHead=false checkout --quiet FETCH_HEAD
    if ($LASTEXITCODE -ne 0) { throw 'git checkout failed' }
}
$head = (git -C $src rev-parse HEAD).Trim()
if ($head -ne $Commit) {
    throw "wireguard-windows is at $head, expected $Commit ($Tag). Delete $src and retry."
}
$dirty = git -C $src status --porcelain --untracked-files=no
if ($dirty) { throw "The wireguard-windows checkout has local changes: $dirty" }
Write-Host "[+] wireguard-windows $Tag at $Commit"

Write-Host '[+] Building tunnel.dll (first run downloads the upstream toolchain)'
& cmd.exe /d /c (Join-Path $src 'embeddable-dll-service\build.bat')
if ($LASTEXITCODE -ne 0) { throw "build.bat failed with exit code $LASTEXITCODE" }

$nt = Join-Path $src '.deps\wireguard-nt'
$sums = @()
foreach ($a in $Arch) {
    $dest = Join-Path $OutDir $a
    New-Item -ItemType Directory -Force $dest | Out-Null
    Copy-Item (Join-Path $src "embeddable-dll-service\$a\tunnel.dll") $dest -Force
    Copy-Item (Join-Path $nt "bin\$a\wireguard.dll") $dest -Force
    Copy-Item (Join-Path $nt 'LICENSE.txt') (Join-Path $dest 'wireguard-nt-LICENSE.txt') -Force
    foreach ($f in 'tunnel.dll', 'wireguard.dll') {
        $h = (Get-FileHash -Algorithm SHA256 (Join-Path $dest $f)).Hash.ToLowerInvariant()
        $sums += "$h  $a/$f"
    }
}
$sums | Set-Content -Encoding ascii (Join-Path $OutDir 'SHA256SUMS')
Write-Host "[+] Done: $((Resolve-Path $OutDir).Path)"
$sums | ForEach-Object { Write-Host "    $_" }
