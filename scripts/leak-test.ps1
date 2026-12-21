<#
.SYNOPSIS
    Checks a running connection for IP, DNS and IPv6 leaks, and
    optionally the kill switch when the tunnel process crashes.

.DESCRIPTION
    Run it elevated (packet capture and process kill need it) while connected,
    for example after `devcli svc connect --country France`.

    Checks:
      1. the tunnel adapter (named in brand.json) is up and routes 1.1.1.1;
      2. NordVPN's IP insights say the public IP is protected (and differs from
         -BaselineIp when given);
      3. DNS: name resolutions produce no port 53 packet outside the tunnel
         address (pktmon capture on every network adapter);
      4. IPv6: a TCP connection to a public IPv6 address fails;
      5. with -CrashTest: the tunnel process is killed, traffic outside the
         tunnel must stay blocked, then the manager must restore the tunnel.

    The only network destinations are api.nordvpn.com (IP insights), the DNS
    names resolved in test 3, 1.1.1.1 and 2606:4700:4700::1111 (Cloudflare,
    TCP connect only, no data sent).

.EXAMPLE
    # Before connecting, note your real IP:
    (Invoke-RestMethod https://api.nordvpn.com/v1/helpers/ips/insights).ip
    # Connected, elevated:
    .\scripts\leak-test.ps1 -BaselineIp 203.0.113.7 -CrashTest
#>
#Requires -RunAsAdministrator
[CmdletBinding()]
param(
    [string] $BaselineIp,
    [switch] $CrashTest,
    [string] $Adapter = (& (Join-Path $PSScriptRoot 'brand.ps1')).tunnel,
    [string] $OutDir = (Join-Path $env:TEMP ((& (Join-Path $PSScriptRoot 'brand.ps1')).id + '-leak-test'))
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
New-Item -ItemType Directory -Force $OutDir | Out-Null
$results = [System.Collections.Generic.List[object]]::new()

function Add-Result([string] $Check, [string] $Status, [string] $Detail) {
    $results.Add([pscustomobject]@{ Check = $Check; Result = $Status; Detail = $Detail })
    $color = @{ PASS = 'Green'; FAIL = 'Red'; INFO = 'Yellow' }[$Status]
    Write-Host ("[{0}] {1}: {2}" -f $Status, $Check, $Detail) -ForegroundColor $color
}

function Test-Tcp([string] $HostAddress, [int] $Port, [int] $TimeoutMs = 3000) {
    $client = [System.Net.Sockets.TcpClient]::new([System.Net.IPAddress]::Parse($HostAddress).AddressFamily)
    try {
        $task = $client.ConnectAsync($HostAddress, $Port)
        return ($task.Wait($TimeoutMs) -and $client.Connected)
    } catch {
        return $false
    } finally {
        $client.Dispose()
    }
}

function Get-Insights {
    Invoke-RestMethod -TimeoutSec 15 'https://api.nordvpn.com/v1/helpers/ips/insights'
}

# 1. Adapter and route
$nic = Get-NetAdapter -Name $Adapter -ErrorAction SilentlyContinue
if (-not $nic -or $nic.Status -ne 'Up') {
    Add-Result 'Adapter' 'FAIL' "$Adapter is not up: connect first"
    $results | Format-Table -AutoSize
    exit 1
}
Add-Result 'Adapter' 'PASS' "$Adapter is up (ifIndex $($nic.ifIndex))"
$route = Find-NetRoute -RemoteIPAddress 1.1.1.1 | Select-Object -First 1
if ($route.InterfaceIndex -eq $nic.ifIndex) {
    Add-Result 'IPv4 route' 'PASS' '1.1.1.1 is routed through the tunnel'
} else {
    Add-Result 'IPv4 route' 'FAIL' "1.1.1.1 goes through ifIndex $($route.InterfaceIndex)"
}

# 2. Public IP
try {
    $ins = Get-Insights
    $detail = "$($ins.ip) ($($ins.city), $($ins.country_code), $($ins.isp)) protected=$($ins.protected)"
    if (-not $ins.protected) {
        Add-Result 'Public IP' 'FAIL' $detail
    } elseif ($BaselineIp -and $ins.ip -eq $BaselineIp) {
        Add-Result 'Public IP' 'FAIL' "still the baseline IP: $detail"
    } else {
        Add-Result 'Public IP' 'PASS' $detail
    }
} catch {
    Add-Result 'Public IP' 'FAIL' "insights unreachable: $($_.Exception.Message)"
}

# 3. DNS leak: no port 53 packet on physical adapters while resolving names.
$dnsServers = (Get-DnsClientServerAddress -InterfaceIndex $nic.ifIndex -AddressFamily IPv4).ServerAddresses -join ', '
Add-Result 'DNS servers' 'INFO' "$Adapter uses $dnsServers"
$etl = Join-Path $OutDir 'dns.etl'
$txt = Join-Path $OutDir 'dns.txt'
pktmon filter remove | Out-Null
pktmon filter add leak-test-dns -p 53 | Out-Null
try {
    pktmon start --capture --comp nics --pkt-size 128 --file-name $etl | Out-Null
    Clear-DnsClientCache
    $names = 'example.com', 'wikipedia.org', 'debian.org', "leak-$([guid]::NewGuid().ToString('N').Substring(0, 8)).example.net"
    foreach ($n in $names) {
        try { Resolve-DnsName $n -DnsOnly -ErrorAction Stop | Out-Null } catch { }
    }
    Start-Sleep -Seconds 2
} finally {
    pktmon stop | Out-Null
    pktmon filter remove | Out-Null
}
pktmon etl2txt $etl --brief --out $txt | Out-Null
# pktmon also sees the tunnel adapter itself, where DNS queries travel in clear
# from the tunnel address before being encrypted: those are not leaks. A leak is
# a port 53 packet from or to any other address.
$tunnelIp = (Get-NetIPAddress -InterfaceIndex $nic.ifIndex -AddressFamily IPv4).IPAddress
$dns = @(Select-String -Path $txt -Pattern '\.53[:\s>]' -ErrorAction SilentlyContinue)
$leaks = @($dns | Where-Object { $_.Line -notmatch ([regex]::Escape("$tunnelIp") + '\.\d+[ :]') })
if ($leaks.Count -eq 0) {
    Add-Result 'DNS leak' 'PASS' "$($dns.Count) DNS packet(s), all inside the tunnel ($tunnelIp)"
} else {
    Add-Result 'DNS leak' 'FAIL' "$($leaks.Count) port 53 packet(s) outside the tunnel, see $txt"
}

# 4. IPv6
if (Test-Tcp '2606:4700:4700::1111' 443) {
    Add-Result 'IPv6 leak' 'FAIL' 'a TCP connection to 2606:4700:4700::1111 succeeded'
} else {
    Add-Result 'IPv6 leak' 'PASS' 'IPv6 traffic is blocked'
}

# 5. Kill switch on tunnel crash
if ($CrashTest) {
    $svc = Get-CimInstance Win32_Service -Filter "Name='WireGuardTunnel`$$Adapter'"
    if (-not $svc -or $svc.ProcessId -eq 0) {
        Add-Result 'Crash test' 'FAIL' 'tunnel service not found'
    } else {
        Write-Host "Killing the tunnel process (pid $($svc.ProcessId))..."
        Stop-Process -Id $svc.ProcessId -Force
        Start-Sleep -Milliseconds 300
        $outside = Test-Tcp '1.1.1.1' 443 2000
        if ($outside) {
            Add-Result 'Kill switch' 'FAIL' 'traffic left the machine while the tunnel was down'
        } else {
            Add-Result 'Kill switch' 'PASS' 'traffic blocked while the tunnel was down'
        }
        $deadline = (Get-Date).AddSeconds(45)
        $back = $false
        while ((Get-Date) -lt $deadline -and -not $back) {
            Start-Sleep -Seconds 2
            try { $back = [bool](Get-Insights).protected } catch { }
        }
        if ($back) {
            Add-Result 'Recovery' 'PASS' 'the manager restored the tunnel'
        } else {
            Add-Result 'Recovery' 'FAIL' 'not protected 45 s after the crash'
        }
    }
}

$results | Format-Table -AutoSize
$results | ConvertTo-Json | Set-Content (Join-Path $OutDir 'results.json')
Write-Host "Details: $OutDir"
if ($results.Result -contains 'FAIL') { exit 1 }
