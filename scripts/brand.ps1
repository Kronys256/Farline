<#
.SYNOPSIS
    Returns the product names from brand.json, the single source of the name.

.EXAMPLE
    $Brand = & (Join-Path $PSScriptRoot 'brand.ps1')
    $Brand.managerService
#>
$path = Join-Path $PSScriptRoot '..\brand.json'
Get-Content -Raw -LiteralPath $path | ConvertFrom-Json
