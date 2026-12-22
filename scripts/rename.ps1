<#
.SYNOPSIS
    Renames the product: rewrites brand.json and the few files that must spell
    the name out (docs, the service binary name, the Tauri configuration).

.DESCRIPTION
    Code never hard-codes the product name: Rust reads brand.json at build time,
    the PowerShell scripts and the UI read it at run or build time. This script
    derives every name from -Name, writes brand.json, replaces the old names in
    the files listed in $LiteralFiles, then lists any other tracked file that
    still mentions the old name.

    Before renaming, uninstall a development service installed under the old
    name (.\scripts\dev-install.ps1 -Uninstall, elevated): its Windows service,
    tunnel and folders carry the old names. See docs/renaming.md.

.EXAMPLE
    .\scripts\rename.ps1 -Name Lodeway -WhatIf
    .\scripts\rename.ps1 -Name Lodeway
    .\scripts\rename.ps1 -Name 'Far Line' -Id farline -Repository https://github.com/Kronys256/Farline
#>
[CmdletBinding(SupportsShouldProcess)]
param(
    [Parameter(Mandatory)]
    [ValidatePattern('^[A-Za-z][A-Za-z0-9 -]{0,40}$')]
    [string] $Name,

    # Lower-case identifier for file, service and pipe names. Default: the name
    # in lower case without spaces or dashes.
    [ValidatePattern('^[a-z][a-z0-9-]{0,24}$')]
    [string] $Id,

    # New repository URL for Cargo.toml and the docs (after renaming the GitHub repository).
    [string] $Repository
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$root = Resolve-Path (Join-Path $PSScriptRoot '..')
$brandPath = Join-Path $root 'brand.json'
$old = Get-Content -Raw -LiteralPath $brandPath | ConvertFrom-Json

if (-not $Id) { $Id = ($Name.ToLowerInvariant() -replace '[^a-z0-9]', '') }
$compact = $Name -replace '[^A-Za-z0-9]', ''
$bundlePrefix = $old.bundleId.Substring(0, $old.bundleId.LastIndexOf('.') + 1)

$new = [ordered]@{
    '$comment'         = $old.'$comment'
    name               = $Name
    id                 = $Id
    managerService     = "${compact}Manager"
    managerDisplayName = "$Name Manager"
    tunnel             = ($Id -replace '-', '') + '0'
    pipe               = "$Id-manager"
    dataDir            = $compact
    serviceExe         = "$Id-service.exe"
    logEnv             = ($Id.ToUpperInvariant() -replace '-', '_') + '_LOG'
    bundleId           = $bundlePrefix + ($Id -replace '-', '')
}

if ($new.name -ceq $old.name -and $new.id -ceq $old.id -and -not $Repository) {
    Write-Host "Already named $Name."
    return
}

# Old value -> new value, longest first so that `farline-service.exe` is
# replaced before `farline`.
$pairs = [System.Collections.Generic.List[object]]::new()
foreach ($key in 'managerDisplayName', 'managerService', 'serviceExe', 'bundleId', 'logEnv', 'pipe', 'tunnel', 'dataDir', 'name', 'id') {
    if ($old.$key -cne $new[$key]) { $pairs.Add(@($old.$key, $new[$key])) }
}
$pairs.Add(@(($old.serviceExe -replace '\.exe$', ''), ($new.serviceExe -replace '\.exe$', '')))
$pairs.Add(@($old.id.ToUpperInvariant(), $new.id.ToUpperInvariant()))
$pairs = @($pairs | Sort-Object { -$_[0].Length })

# The repository URL changes only with -Repository: it is shielded from the
# name replacements, then put back (or replaced).
$oldRepo = (Select-String -LiteralPath (Join-Path $root 'Cargo.toml') -Pattern '^repository = "(.+)"').Matches[0].Groups[1].Value
$repoToken = '@@REPOSITORY_URL@@'
$newRepo = if ($Repository) { $Repository } else { $oldRepo }

# Files that spell the name out. Everything else reads brand.json.
$LiteralFiles = @(
    'Cargo.toml'                    # repository URL only
    'crates/service/Cargo.toml'     # [[bin]] name of the service executable
    'src-tauri/tauri.conf.json'     # productName, identifier, window title
    'src-tauri/tauri.windows.conf.json'  # window title, service executable
    'src-tauri/tauri.linux.conf.json'    # paths of the packages
    'src-tauri/linux/manager.service', 'src-tauri/linux/sysusers.conf'
    'src-tauri/linux/postinst.sh', 'src-tauri/linux/prerm.sh'
    'src-tauri/Cargo.toml'
    'src-tauri/windows/hooks.nsh'    # service executable, Run value
    'README.md', 'README.fr.md', 'SECURITY.md', 'CONTRIBUTING.md', 'THIRD_PARTY_NOTICES.md'
) + @(Get-ChildItem -Path (Join-Path $root 'docs'), (Join-Path $root '.github') -Recurse -File -Include *.md, *.yml -ErrorAction SilentlyContinue |
        ForEach-Object { $_.FullName.Substring($root.Path.Length + 1) -replace '\\', '/' })

Write-Host "Renaming $($old.name) -> $Name"
foreach ($p in $pairs) { Write-Host ("  {0,-36} -> {1}" -f $p[0], $p[1]) }

$utf8 = [System.Text.UTF8Encoding]::new($false)
foreach ($rel in $LiteralFiles | Select-Object -Unique) {
    $path = Join-Path $root $rel
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { continue }
    $text = [IO.File]::ReadAllText($path)
    # Keep a byte order mark where there is one (the NSIS hooks need it).
    $head = [IO.File]::ReadAllBytes($path) | Select-Object -First 3
    $bom = ($head.Count -eq 3 -and $head[0] -eq 0xEF -and $head[1] -eq 0xBB -and $head[2] -eq 0xBF)
    $updated = $text.Replace($oldRepo, $repoToken)
    foreach ($p in $pairs) { $updated = $updated.Replace($p[0], $p[1]) }
    $updated = $updated.Replace($repoToken, $newRepo)
    if ($updated -cne $text -and $PSCmdlet.ShouldProcess($rel, 'replace old names')) {
        [IO.File]::WriteAllText($path, $updated, [System.Text.UTF8Encoding]::new($bom))
        Write-Host "[+] $rel"
    }
}

if ($PSCmdlet.ShouldProcess('brand.json', 'write new names')) {
    # Written by hand: Windows PowerShell 5.1's ConvertTo-Json pads with extra spaces.
    $lines = foreach ($k in $new.Keys) { '  {0}: {1}' -f (ConvertTo-Json $k), (ConvertTo-Json $new[$k]) }
    [IO.File]::WriteAllText($brandPath, "{`n" + ($lines -join ",`n") + "`n}`n", $utf8)
    Write-Host '[+] brand.json'
}

# Anything left? (git history, the lock files and this script's own examples do not count.)
Push-Location $root
try {
    $left = git grep -I -l -i -e $old.name -e $old.id -- . ':!brand.json' ':!Cargo.lock' ':!pnpm-lock.yaml' ':!scripts/rename.ps1' 2>$null
} finally {
    Pop-Location
}
if ($left -and -not $WhatIfPreference) {
    Write-Warning "These tracked files still mention '$($old.name)' or '$($old.id)'; check them by hand (the repository URL changes only with -Repository):"
    $left | ForEach-Object { Write-Warning "  $_" }
}

Write-Host @"

Next steps:
  1. cargo build --workspace; pnpm --dir ui build   (Cargo.lock updates itself)
  2. Review and commit: git diff
  3. Rename the GitHub repository if needed, then: git remote set-url origin <new url>
  4. Reinstall the development service: .\scripts\dev-install.ps1 (elevated)
"@
