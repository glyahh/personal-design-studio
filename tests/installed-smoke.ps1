param(
    [Parameter(Mandatory)] [string] $InstallDirectory,
    [switch] $Launch
)

$ErrorActionPreference = 'Stop'
$installPath = (Resolve-Path -LiteralPath $InstallDirectory).ProviderPath
$application = Join-Path $installPath 'personal-design-studio.exe'
$desktopLink = Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) 'Personal Design Studio.lnk'
$startMenuLink = Join-Path ([Environment]::GetFolderPath('Programs')) 'Personal Design Studio\Personal Design Studio.lnk'
$shell = New-Object -ComObject WScript.Shell

foreach ($file in @($application, $desktopLink, $startMenuLink)) {
    if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { throw "Missing installation file: $file" }
}
foreach ($link in @($desktopLink, $startMenuLink)) {
    $target = $shell.CreateShortcut($link).TargetPath
    if ($target -ne $application) { throw "Unexpected shortcut target: $link -> $target" }
}

$uninstall = Get-ChildItem -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall' |
    Get-ItemProperty | Where-Object { $_.DisplayName -eq 'Personal Design Studio' -and $_.UninstallString }
if (@($uninstall).Count -ne 1) { throw 'Expected one current-user Windows uninstall entry' }
$uninstallExecutable = $uninstall.UninstallString.Trim('"')
if ((Split-Path -Path $uninstallExecutable) -ne $installPath -or -not (Test-Path -LiteralPath $uninstallExecutable -PathType Leaf)) {
    throw 'The Windows uninstall entry does not point to this installation'
}

function Get-StudioProcess {
    Get-Process -Name 'personal-design-studio' -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -eq $application }
}

function Get-StudioWebViewProcesses {
    $profile = Join-Path $installPath 'WebView2'
    Get-CimInstance Win32_Process -Filter "Name = 'msedgewebview2.exe'" |
        Where-Object { $_.CommandLine -and $_.CommandLine.Contains($profile, [StringComparison]::OrdinalIgnoreCase) }
}

$launches = @()
if ($Launch) {
    if (Get-StudioProcess) { throw 'Close this installer instance before the cold launch check' }
    if (Get-NetTCPConnection -LocalPort 1420 -State Listen -ErrorAction SilentlyContinue) {
        throw 'The development port must be idle for the production launch check'
    }

    foreach ($entry in @($application, $desktopLink)) {
        $timer = [Diagnostics.Stopwatch]::StartNew()
        $launchOptions = @{ FilePath = $entry }
        if ($entry -eq $application) {
            $launchOptions.Environment = @{ Path = "$env:SystemRoot\System32;$env:SystemRoot" }
        }
        Start-Process @launchOptions
        $studio = $null
        try {
            do {
                $studio = Get-StudioProcess | Where-Object {
                    $_.MainWindowHandle -ne 0 -and $_.MainWindowTitle -eq 'Personal Design Studio'
                } | Select-Object -First 1
                if (-not $studio) { Start-Sleep -Milliseconds 50 }
            } until ($studio -or $timer.Elapsed.TotalSeconds -ge 15)
            if (-not $studio) { throw "The Personal Design Studio window did not appear after launching $entry" }
            $windowAvailableMs = [Math]::Round($timer.Elapsed.TotalMilliseconds)

            Start-Process -FilePath $application
            Start-Sleep -Milliseconds 500
            $instances = @(Get-StudioProcess)
            if ($instances.Count -ne 1 -or $instances[0].Id -ne $studio.Id) {
                throw "A second launch did not retain the original process for $entry"
            }
            $launches += [pscustomobject]@{
                Entry = $entry
                Pid = $studio.Id
                Title = $studio.MainWindowTitle
                WindowAvailableMs = $windowAvailableMs
            }
        } finally {
            if ($studio -and -not $studio.HasExited) {
                $studio.Refresh()
                $closeSent = $studio.CloseMainWindow()
                if (-not $closeSent -or -not $studio.WaitForExit(10000)) {
                    throw "Studio did not exit normally after launching $entry (process $($studio.Id), close requested $closeSent)"
                }
            }
        }
        $browserExit = [Diagnostics.Stopwatch]::StartNew()
        while (Get-StudioWebViewProcesses) {
            if ($browserExit.Elapsed.TotalSeconds -ge 10) {
                throw "Studio WebView2 processes remained after closing $entry"
            }
            Start-Sleep -Milliseconds 200
        }
    }
}

[pscustomobject]@{
    Application = $application
    Version = (Get-Item -LiteralPath $application).VersionInfo.ProductVersion
    DesktopShortcut = $desktopLink
    StartMenuShortcut = $startMenuLink
    Uninstaller = $uninstallExecutable
    Launches = $launches
} | ConvertTo-Json -Depth 4
