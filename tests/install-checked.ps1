param(
    [Parameter(Mandatory)] [string] $Installer,
    [Parameter(Mandatory)] [string] $InstallDirectory
)

$ErrorActionPreference = 'Stop'
if (Get-Process -Name 'personal-design-studio' -ErrorAction SilentlyContinue) {
    throw 'Close Personal Design Studio before verifying the upgrade.'
}

$library = Join-Path $env:LOCALAPPDATA 'com.personal-design-studio.desktop/library'
$protectedFiles = @(
    foreach ($name in 'studio-config.json', 'studio-names.json') {
        $path = Join-Path $InstallDirectory $name
        if (Test-Path -LiteralPath $path -PathType Leaf) { Get-Item -LiteralPath $path }
    }
    if (Test-Path -LiteralPath $library) {
        Get-ChildItem -LiteralPath $library -File -Recurse -Force |
            Where-Object { $_.Name -notlike '*.sqlite3-shm' }
    }
)

$baseline = foreach ($file in $protectedFiles) {
    Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256
}
$installerArgs = @('/S')
if (Test-Path -LiteralPath (Join-Path $InstallDirectory 'personal-design-studio.exe')) {
    $installerArgs += '/UPDATE'
}
$installerArgs += "/D=$InstallDirectory"
$install = Start-Process -FilePath $Installer -ArgumentList $installerArgs -WindowStyle Hidden -Wait -PassThru
if ($install.ExitCode -ne 0) { throw "Installer returned $($install.ExitCode)" }

foreach ($file in $baseline) {
    if (!(Test-Path -LiteralPath $file.Path -PathType Leaf) -or
        (Get-FileHash -LiteralPath $file.Path -Algorithm SHA256).Hash -ne $file.Hash) {
        throw "Upgrade changed $($file.Path). Stop before launching the new client and compare the backup."
    }
}
Write-Host "Verified $($protectedFiles.Count) existing configuration and library files before first launch."
