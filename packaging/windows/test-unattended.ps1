# Only for clean, disposable Windows runners. Never touch a developer's install.
$ErrorActionPreference = "Stop"
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:VELO_RUNNER_TYPE -ne 'github-hosted') {
    throw 'Expected a GitHub-hosted runner'
}
$setup = (Get-Item dist/Velo-Setup-*-x64.exe).FullName
$version = (Get-Item target/velo-payload/velo.exe).VersionInfo.FileVersion
$dir = "$env:LOCALAPPDATA\Programs\Velo"
$arp = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Velo'
$run = 'HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run'
$marker = "$env:LOCALAPPDATA\velo\upgrade-probe.txt"
function Get-VeloStartup {
    # Registry.GetValue returns the supplied default for an absent value.
    # Access errors still terminate the test.
    [Microsoft.Win32.Registry]::GetValue($run, 'Velo', $null)
}
$startup = Get-VeloStartup
function Invoke-QuietSetup($File, $Arguments) {
    $process = Start-Process -FilePath $File -ArgumentList $Arguments -WindowStyle Hidden -PassThru
    if (!$process.WaitForExit(90000)) { throw 'Unattended setup timed out' }
    if ($process.ExitCode -ne 0) { throw "Unattended setup exited $($process.ExitCode)" }
}
function Test-VeloInstall {
    $record = Get-ItemProperty -LiteralPath $arp
    if ($record.DisplayName -ne 'Velo' -or $record.DisplayVersion -ne $version -or $record.Publisher -ne 'Ruchin Audichya') { throw 'Wrong registration' }
    if ($record.QuietUninstallString -ne ('"{0}\uninstall.exe" --uninstall --quiet' -f $dir)) { throw 'Wrong quiet uninstall command' }
    if ((Get-Item "$dir\velo.exe").VersionInfo.FileVersion -ne $version) { throw 'Wrong payload version' }
    if ((Get-VeloStartup) -ne $startup) { throw 'Silent install changed startup' }
}
function Test-VeloRemoval {
    Invoke-QuietSetup "$dir\uninstall.exe" '--uninstall --quiet'
    for ($i=0; $i -lt 30 -and (Test-Path $dir); $i++) { Start-Sleep -Seconds 1 }
    if (Test-Path $arp) { throw 'Silent uninstall left an Apps & Features record' }
    if (Test-Path $dir) {
        Get-ChildItem -Force -LiteralPath $dir | Select-Object Name,Length | Out-Host
        throw 'Silent uninstall left its installation directory'
    }
    if ((Get-Content $marker) -ne 'synthetic marker') { throw 'Profile marker lost' }
}
if ((Test-Path $dir) -or (Test-Path $arp)) { throw 'Expected a clean runner' }
Invoke-QuietSetup $setup '--quiet'
Test-VeloInstall
New-Item -ItemType Directory -Force (Split-Path $marker) | Out-Null
Set-Content $marker 'synthetic marker'
Test-VeloRemoval
function Test-VeloUpgrade($Baseline, $Digest) {
    Write-Host "Checking upgrade from $Baseline"
    $old = "$env:RUNNER_TEMP/Velo-Setup-$Baseline-x64.exe"
    Invoke-WebRequest "https://github.com/Ruchin-Audichya/velo/releases/download/v$Baseline/Velo-Setup-$Baseline-x64.exe" -OutFile $old
    if ((Get-FileHash $old).Hash -ne $Digest) { throw "Unexpected $Baseline installer" }
    Invoke-QuietSetup $old '--quiet'
    if ((Get-Item "$dir\velo.exe").VersionInfo.FileVersion -ne $Baseline) { throw 'Wrong baseline' }
    $startup = Get-VeloStartup
    # Velo updating itself. While a window is open nothing may happen to it.
    $window = "$env:RUNNER_TEMP/open-$Baseline/velo.exe"
    New-Item -ItemType Directory -Force (Split-Path $window) | Out-Null
    Copy-Item "$env:SystemRoot/System32/ping.exe" $window
    $open = Start-Process -FilePath $window -ArgumentList '-n 120 127.0.0.1' -WindowStyle Hidden -PassThru
    $waiting = Start-Process -FilePath $setup -ArgumentList '--quiet --after-close' -WindowStyle Hidden -PassThru
    if (!$waiting.WaitForExit(90000)) { throw 'The update never gave up on an open window' }
    if ($open.HasExited) { throw 'The update closed an open window' }
    if ((Get-Item "$dir\velo.exe").VersionInfo.FileVersion -ne $Baseline) { throw 'The update went in under an open window' }
    Stop-Process -Id $open.Id
    $open.WaitForExit()
    # With the window gone it goes in, and the service that was running runs again.
    $service = Start-Process -FilePath "$dir\velod.exe" -ArgumentList '--headless' -WindowStyle Hidden -PassThru
    Start-Sleep -Seconds 2
    if ($service.HasExited) { throw "The $Baseline service failed to start" }
    Invoke-QuietSetup $setup '--quiet --after-close'
    Test-VeloInstall
    if (!$service.WaitForExit(10000)) { throw 'The old service is still running' }
    Start-Sleep -Seconds 3
    $after = @(Get-Process velod -ErrorAction SilentlyContinue)
    if ($after.Count -ne 1 -or $after[0].Path -ne "$dir\velod.exe") { throw 'The service was not started again' }
    Write-Host 'Verified an update by itself: waits for the window, then goes in and starts the service again'
    Test-VeloRemoval
    if ($Baseline -eq '2.0.0') {
        # Reinstall the verified baseline on the same unlinked profile.
        Invoke-QuietSetup $old '--quiet'
        if ((Get-Item "$dir\velo.exe").VersionInfo.FileVersion -ne $Baseline) { throw 'Rollback failed' }
        $restored = Start-Process -FilePath "$dir\velod.exe" -ArgumentList '--headless' -WindowStyle Hidden -PassThru
        Start-Sleep -Seconds 3
        if ($restored.HasExited) { throw 'Restored service failed to start' }
        Test-VeloRemoval
        Write-Host 'Restored 2.0.0 and preserved the synthetic marker'
    }
}
Test-VeloUpgrade '1.7.2' 'cde5fb496dfc567e2b60860714f9e266b62aa0a1c70932b74cbe31b8d70622a6'
Test-VeloUpgrade '2.0.0' '7e7608ac52ad53887309f25e9c46c5f0c9bbabb44af6baf0725ccfa010f58d63'
