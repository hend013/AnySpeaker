# Only the explicitly requested action can change firewall settings.
[CmdletBinding(SupportsShouldProcess)]
param(
    [ValidateSet("Show", "Allow", "Remove")]
    [string] $Action = "Show",
    [string] $InterfaceAlias,
    [string] $Phone,
    [switch] $WebRTC
)
$ErrorActionPreference = "Stop"
$group = "AnySpeaker private playback"
$rules = @(Get-NetFirewallRule -Group $group -ErrorAction SilentlyContinue)
if ($Action -eq "Show") {
    Get-NetConnectionProfile | Format-Table InterfaceAlias, NetworkCategory
    $rules | Format-Table Name, Enabled, Profile, Action
    $rules | Get-NetFirewallAddressFilter | Format-Table LocalAddress, RemoteAddress
    return
}
if ($Action -eq "Remove") {
    foreach ($rule in $rules) {
        if ($rule.Name -in @("AnySpeaker-TCP-8090","AnySpeaker-UDP-8090") -and
            $PSCmdlet.ShouldProcess($rule.Name, "Remove AnySpeaker firewall rule")) {
            Remove-NetFirewallRule -InputObject $rule
        }
    }
    return
}
$program = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot "AnySpeaker.exe")).Path
if (!$Phone -or !$InterfaceAlias -or [WildcardPattern]::ContainsWildcardCharacters($InterfaceAlias)) {
    throw "Specify the Wi-Fi or Ethernet interface name and the receiving device's IPv4 address."
}
$profile = @(Get-NetConnectionProfile | Where-Object InterfaceAlias -eq $InterfaceAlias)
if ($profile.Count -ne 1 -or $profile[0].NetworkCategory -ne "Private") {
    throw "Choose a single trusted Private network. Public networks are excluded."
}
if ($Phone -notmatch '^(10\.|192\.168\.|172\.(1[6-9]|2[0-9]|3[01])\.)' -or
    $Phone -notmatch '^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+$' -or ([ipaddress]$Phone).ToString() -ne $Phone) {
    throw "Supply the receiving device's private IPv4 address."
}
function Test-PhoneSubnet($Address) {
    $prefix = $Address.PrefixLength
    if ($prefix -lt 8 -or $prefix -gt 30 -or $Address.IPAddress -eq $Phone) { return $false }
    $a = ([ipaddress]$Address.IPAddress).GetAddressBytes()
    $b = ([ipaddress]$Phone).GetAddressBytes()
    for ($bit = 0; $bit -lt $prefix; $bit++) {
        $i = $bit -shr 3
        $mask = 128 -shr ($bit % 8)
        if (($a[$i] -band $mask) -ne ($b[$i] -band $mask)) { return $false }
    }
    return $true
}
$local = @(Get-NetIPAddress -InterfaceIndex $profile[0].InterfaceIndex -AddressFamily IPv4 |
    Where-Object { Test-PhoneSubnet $_ })
if ($local.Count -ne 1) { throw "Use the same local subnet as the computer." }
$protocols = @("TCP")
if ($WebRTC) { $protocols += "UDP" }
foreach ($protocol in $protocols) {
    $name = "AnySpeaker-$protocol-8090"
    if ($rules.Name -contains $name) {
        Write-Warning "$name already exists. Check the addresses before reusing it."
        continue
    }
    if ($PSCmdlet.ShouldProcess("$program on $InterfaceAlias", "Allow $Phone to $($local[0].IPAddress) $protocol 8090")) {
        New-NetFirewallRule -Name $name -DisplayName $name -Group $group -Program $program `
            -Direction Inbound -Action Allow -Profile Private -InterfaceAlias $InterfaceAlias `
            -LocalAddress $local[0].IPAddress -RemoteAddress $Phone -Protocol $protocol `
            -LocalPort 8090 -EdgeTraversalPolicy Block
    }
}
