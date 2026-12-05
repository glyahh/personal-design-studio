param([Parameter(Mandatory)] [string] $ManifestPath)

$ErrorActionPreference = 'Stop'

# Versions from the upstream tauri-v2.9.5 release Cargo.lock.
$releaseVersions = [ordered]@{
    'tauri-macros' = '2.5.2'
    'tauri-codegen' = '2.5.2'
    'tauri-runtime' = '2.9.2'
    'tauri-utils' = '2.8.1'
    'wry' = '0.53.4'
}

foreach ($package in $releaseVersions.Keys) {
    cargo update --manifest-path $ManifestPath -p $package --precise $releaseVersions[$package]
    if ($LASTEXITCODE -ne 0) { throw "Could not pin $package to $($releaseVersions[$package])" }
}
