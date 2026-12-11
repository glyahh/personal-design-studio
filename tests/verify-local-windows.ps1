param(
    [Parameter(Mandatory)] [string] $NativeDriver,
    [Parameter(Mandatory)] [string] $InstallDirectory,
    [Parameter(Mandatory)] [string] $EvidenceDirectory
)

$ErrorActionPreference = 'Stop'
$project = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$driver = (Resolve-Path -LiteralPath $NativeDriver).Path
$installPath = (Resolve-Path -LiteralPath $InstallDirectory).Path
$application = Join-Path $installPath 'personal-design-studio.exe'
if (Get-Process -Name 'personal-design-studio' -ErrorAction SilentlyContinue) {
    throw 'Close Personal Design Studio before running the local Windows acceptance test'
}
if (Test-Path -LiteralPath $EvidenceDirectory) { throw 'Use a new directory for the acceptance evidence' }
$evidence = (New-Item -ItemType Directory -Path $EvidenceDirectory).FullName
$driverSignature = Get-AuthenticodeSignature -LiteralPath $driver
if ($driverSignature.Status -ne 'Valid' -or $driverSignature.SignerCertificate.Subject -notmatch 'Microsoft Corporation') {
    throw 'The Edge WebDriver signature is not valid'
}
$runtime = Get-ItemPropertyValue -LiteralPath 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}' -Name pv
$driverVersion = (Get-Item -LiteralPath $driver).VersionInfo.ProductVersion
if ($runtime -ne $driverVersion) { throw "Edge WebDriver $driverVersion does not match installed WebView2 $runtime" }
Get-Command tauri-driver.exe -ErrorAction Stop | Out-Null

function Invoke-Gate {
    param([string] $Name, [string] $Command, [string[]] $Arguments)
    Write-Host "Running $Name"
    & $Command @Arguments 2>&1 | Tee-Object -FilePath (Join-Path $evidence "$Name.log")
    if ($LASTEXITCODE -ne 0) { throw "$Name exited with code $LASTEXITCODE" }
}

$shell = (Get-Process -Id $PID).Path
$manifest = 'src-tauri/Cargo.toml'
$target = 'x86_64-pc-windows-msvc'
Push-Location -LiteralPath $project
try {
    $commit = git rev-parse HEAD
    if ($LASTEXITCODE -ne 0) { throw 'Could not identify the source commit' }
    if (@(git status --porcelain --untracked-files=no).Count -ne 0) { throw 'Commit tracked source changes before producing an acceptance receipt' }
    Invoke-Gate existing-installation $shell @('-NoProfile', '-File', 'tests/installed-smoke.ps1', '-InstallDirectory', $installPath)
    Invoke-Gate dependencies pnpm.cmd @('install', '--frozen-lockfile', '--offline')
    Invoke-Gate format cargo @('fmt', '--manifest-path', $manifest, '--all', '--', '--check')
    Invoke-Gate frontend pnpm.cmd @('build')
    Invoke-Gate clippy cargo @('clippy', '--manifest-path', $manifest, '--locked', '--target', $target, '--release', '--all-targets', '--', '-D', 'warnings')
    Invoke-Gate rust-tests cargo @('test', '--manifest-path', $manifest, '--locked', '--target', $target, '--release')
    Invoke-Gate browser pnpm.cmd @('test:browser')
    Invoke-Gate installer node.exe @('node_modules/@tauri-apps/cli/tauri.js', 'build', '--target', $target, '--bundles', 'nsis', '--', '--locked')

    $targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'src-tauri/target' }
    $bundle = Join-Path $targetDir "$target/release"
    $version = (Get-Content -Raw -LiteralPath 'src-tauri/tauri.conf.json' | ConvertFrom-Json).version
    $installers = @(Get-ChildItem -LiteralPath "$bundle/bundle/nsis" -Filter "*_${version}_x64-setup.exe" -File)
    if ($installers.Count -ne 1) { throw 'Expected exactly one NSIS release candidate' }
    if (Get-Process -Name 'personal-design-studio' -ErrorAction SilentlyContinue) {
        throw 'Studio is open. The existing installation was left intact.'
    }
    $installer = $installers[0]
    $checksum = (Get-FileHash -LiteralPath $installer.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    $installerCopy = Join-Path $evidence $installer.Name
    Copy-Item -LiteralPath $installer.FullName -Destination $installerCopy
    if ((Get-FileHash -LiteralPath $installerCopy -Algorithm SHA256).Hash -ne $checksum) { throw 'Evidence installer checksum differs' }
    "$checksum  $($installer.Name)" | Set-Content -LiteralPath "$installerCopy.sha256" -Encoding ascii
    Invoke-Gate candidate pnpm.cmd @('test:desktop', "$bundle/personal-design-studio.exe", $driver, (Join-Path $evidence 'candidate.png'))
    & (Join-Path $PSScriptRoot 'install-checked.ps1') -Installer $installerCopy -InstallDirectory $installPath
    $applicationHash = (Get-FileHash -LiteralPath $application -Algorithm SHA256).Hash
    if ((Get-FileHash -LiteralPath "$bundle/personal-design-studio.exe" -Algorithm SHA256).Hash -ne $applicationHash) {
        throw 'Installed executable differs from the local release build'
    }

    Invoke-Gate shortcuts-and-exit $shell @('-NoProfile', '-File', 'tests/installed-smoke.ps1', '-InstallDirectory', $installPath, '-Launch')
    Invoke-Gate desktop pnpm.cmd @('test:desktop', $application, $driver, (Join-Path $evidence 'gallery.png'))
    Invoke-Gate preview-boundary $shell @('-NoProfile', '-File', 'tests/webview-contract/Invoke-WebviewContract.ps1', '-FixtureRoot', (Join-Path $evidence 'webview-fixture'))
    [pscustomobject]@{
        SourceCommit = $commit
        Installer = $installer.Name
        InstallerSha256 = $checksum
        InstallerBytes = $installer.Length
        InstalledExecutable = $application
        InstalledExecutableSha256 = $applicationHash
        WebView2Version = $runtime
        Verification = 'Local Windows acceptance'
    } | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $evidence 'receipt.json')
} finally {
    Pop-Location
}
