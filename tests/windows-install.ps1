# On a clean Windows runner, check the actual installer without starting playback.
$ErrorActionPreference = 'Stop'
$installers = @(Get-ChildItem -LiteralPath (Join-Path $PSScriptRoot '..\dist') -Filter 'AnySpeaker-*.exe' -File)
if ($installers.Count -ne 1) { throw 'Expected one Windows installer in dist' }

$app = Join-Path $env:LOCALAPPDATA 'Programs\AnySpeaker'
$program = Join-Path $app 'AnySpeaker.exe'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'AnySpeaker.lnk'
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\app.anyspeaker.desktop_is1'
$uninstaller = Join-Path $app 'unins000.exe'
foreach ($path in @($app, $shortcut, $key)) {
    if (Test-Path -LiteralPath $path) { throw "Use a clean test account. Found $path" }
}

function Invoke-Setup($File) {
    $process = Start-Process -FilePath $File -Wait -PassThru -ArgumentList @(
        '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/SP-'
    )
    if ($process.ExitCode -ne 0) { throw "$File exited with $($process.ExitCode)" }
}

try {
    # Reinstalling should update the same app, with a single removal entry.
    foreach ($pass in 1..2) {
        Invoke-Setup $installers[0].FullName
        $entry = Get-ItemProperty -LiteralPath $key
        if ($entry.DisplayName -ne 'AnySpeaker' -or $entry.UninstallString.Trim('"') -ne $uninstaller) {
            throw 'Missing or incorrect Settings uninstall entry'
        }
        foreach ($file in @('AnySpeaker.exe', 'LICENSE', 'opus-LICENSE.txt', 'Third-party notices.txt',
                             'Firewall.ps1', 'docs\FIREWALL.md', 'docs\GUIDE.md', 'docs\sync.html', 'unins000.exe')) {
            if (!(Test-Path -LiteralPath (Join-Path $app $file) -PathType Leaf)) { throw "Missing $file" }
        }
        $shell = New-Object -ComObject WScript.Shell
        if (!(Test-Path -LiteralPath $shortcut) -or $shell.CreateShortcut($shortcut).TargetPath -ne $program) {
            throw 'Missing or incorrect Start menu shortcut'
        }
    }
    $binary = [IO.File]::ReadAllBytes($program)
    $pe = [BitConverter]::ToInt32($binary, 60)
    if ([BitConverter]::ToUInt16($binary, 0) -ne 0x5a4d -or
        [BitConverter]::ToUInt32($binary, $pe) -ne 0x4550 -or
        [BitConverter]::ToUInt16($binary, $pe + 4) -ne 0x8664) {
        throw 'Expected a Windows x64 application'
    }
} finally {
    if (Test-Path -LiteralPath $uninstaller) { Invoke-Setup $uninstaller }
}
foreach ($path in @($app, $shortcut, $key)) {
    if (Test-Path -LiteralPath $path) { throw "Uninstall left $path" }
}
'Windows installation, upgrade and removal passed'
