# Run the packaged helper with local test doubles, never the system firewall.
$ErrorActionPreference = 'Stop'
$fixture = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
$null = New-Item -Type Directory -Path $fixture
try {
    Copy-Item (Join-Path $PSScriptRoot '../packaging/windows/Firewall.ps1') $fixture
    $null = New-Item -Path (Join-Path $fixture 'AnySpeaker.exe') -ItemType File
    $helper = Join-Path $fixture 'Firewall.ps1'
    $created = [Collections.Generic.List[object]]::new()
    $removed = [Collections.Generic.List[object]]::new()
    $category = 'Private'
    function Get-NetFirewallRule { param($Group, $ErrorAction) return $created.ToArray() }
    function Get-NetConnectionProfile {
        [PSCustomObject]@{InterfaceAlias='Wi-Fi'; NetworkCategory=$category; InterfaceIndex=5}
    }
    function Get-NetIPAddress {
        param($InterfaceIndex,$AddressFamily)
        [PSCustomObject]@{IPAddress='192.168.1.8';PrefixLength=24}
    }
    function New-NetFirewallRule {
        param($Name,$DisplayName,$Group,$Program,$Direction,$Action,$Profile,$InterfaceAlias,
              $LocalAddress,$RemoteAddress,$Protocol,$LocalPort,$EdgeTraversalPolicy)
        $created.Add([pscustomobject]$PSBoundParameters)
    }
    function Remove-NetFirewallRule { param($InputObject) $removed.Add($InputObject.Name) }
    function Expect-Rejected($Address) {
        try { & $helper -Action Allow -Phone $Address -InterfaceAlias 'Wi-Fi' }
        catch { return }
        throw "Expected the helper to reject $Address"
    }
    Expect-Rejected '192.168.2.9'
    Expect-Rejected '8.8.8.8'
    Expect-Rejected '192.168.1.8'
    $category='Public'
    Expect-Rejected '192.168.1.9'
    $category='Private'
    & $helper -Action Allow -Phone 192.168.1.9 -InterfaceAlias Wi-Fi -WhatIf
    if ($created.Count -ne 0) { throw 'Preview changed settings' }
    & $helper -Action Allow -Phone 192.168.1.9 -InterfaceAlias Wi-Fi -WebRTC
    if ($created.Count -ne 2 -or ($created.Protocol -join ',') -ne 'TCP,UDP') { throw 'Wrong ports' }
    foreach ($item in $created) {
        if ($item.Profile -ne 'Private' -or $item.RemoteAddress -ne '192.168.1.9' -or
            $item.LocalAddress -ne '192.168.1.8' -or $item.LocalPort -ne 8090 -or
            $item.Program -ne (Join-Path $fixture 'AnySpeaker.exe') -or $item.InterfaceAlias -ne 'Wi-Fi' -or
            $item.EdgeTraversalPolicy -ne 'Block' -or $item.Direction -ne 'Inbound') {
            throw 'Incorrect firewall scope'
        }
    }
    & $helper -Action Remove
    if ($removed.Count -ne 2) { throw 'Rule removal failed' }
    'Windows firewall helper tests passed'
} finally {
    Remove-Item -LiteralPath $fixture -Recurse -Force
}
