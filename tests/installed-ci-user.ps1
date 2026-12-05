param(
    [Parameter(Mandatory)] [string] $Installer,
    [Parameter(Mandatory)] [string] $InstallDirectory,
    [Parameter(Mandatory)] [string] $Node,
    [Parameter(Mandatory)] [string] $DriverRoot
)

$ErrorActionPreference = 'Stop'
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$principal = [Security.Principal.WindowsPrincipal]::new($identity)
if ($principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'The installed WebView2 test must run as a standard user'
}

$install = Start-Process -FilePath $Installer -ArgumentList '/S', "/D=$InstallDirectory" -WindowStyle Hidden -Wait -PassThru
if ($install.ExitCode -ne 0) { throw "Installer returned $($install.ExitCode)" }
& (Join-Path $PSScriptRoot 'installed-smoke.ps1') -InstallDirectory $InstallDirectory

$env:PATH = "$(Join-Path $DriverRoot 'bin');$env:PATH"
$edge = Join-Path $DriverRoot 'msedgedriver.exe'
$application = Join-Path $InstallDirectory 'personal-design-studio.exe'
& $Node (Join-Path $PSScriptRoot 'desktop.e2e.mjs') $application $edge
exit $LASTEXITCODE
