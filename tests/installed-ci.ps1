param(
    [Parameter(Mandatory)] [string] $Installer,
    [Parameter(Mandatory)] [string] $DriverRoot
)

$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or -not $env:RUNNER_TEMP) { throw 'This account setup runs only on the disposable GitHub runner' }
$installerPath = (Resolve-Path -LiteralPath $Installer).Path
$driverPath = (Resolve-Path -LiteralPath $DriverRoot).Path
$node = (Get-Command node.exe).Source
$testScript = Join-Path $PSScriptRoot 'installed-ci-user.ps1'
$current = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
$elevated = $current.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
$testRoot = Join-Path $env:RUNNER_TEMP ('studio-standard-' + [Guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Path $testRoot | Out-Null
$installDirectory = Join-Path $testRoot 'PersonalDesignStudio'
"Hosted step running as administrator: $elevated"

if (-not $elevated) {
    & $testScript -Installer $installerPath -InstallDirectory $installDirectory -Node $node -DriverRoot $driverPath
    exit $LASTEXITCODE
}

$accountName = 'pds-' + [Guid]::NewGuid().ToString('N').Substring(0, 10)
$password = ConvertTo-SecureString ([Guid]::NewGuid().ToString('N') + 'aA7!') -AsPlainText -Force
$account = New-LocalUser -Name $accountName -Password $password -Description 'Personal Design Studio CI standard user'
try {
    $users = Get-LocalGroup -SID 'S-1-5-32-545'
    if (-not (Get-LocalGroupMember -Group $users | Where-Object { $_.SID -eq $account.SID })) {
        Add-LocalGroupMember -Group $users -Member $account
    }
    $trustee = "*$($account.SID.Value)"
    & icacls.exe $testRoot /grant "${trustee}:(OI)(CI)M" | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Could not grant the test user access to its workspace' }

    $pwsh = (Get-Process -Id $PID).Path
    $argumentLine = '-NoProfile -NonInteractive -File "{0}" -Installer "{1}" -InstallDirectory "{2}" -Node "{3}" -DriverRoot "{4}"' -f `
        $testScript, $installerPath, $installDirectory, $node, $driverPath
    $stdout = Join-Path $testRoot 'desktop-out.log'
    $stderr = Join-Path $testRoot 'desktop-error.log'
    $credential = [PSCredential]::new("$env:COMPUTERNAME\$accountName", $password)
    $smoke = Start-Process -FilePath $pwsh -ArgumentList $argumentLine -Credential $credential -LoadUserProfile -UseNewEnvironment `
        -WorkingDirectory $testRoot -WindowStyle Hidden -RedirectStandardOutput $stdout -RedirectStandardError $stderr -PassThru
    if (-not $smoke.WaitForExit(150000)) {
        $smoke.Kill()
        throw 'The standard-user desktop smoke test did not exit'
    }
    Get-Content -LiteralPath $stdout
    Get-Content -LiteralPath $stderr
    if ($smoke.ExitCode -ne 0) { throw "The standard-user desktop smoke test exited with $($smoke.ExitCode)" }
} finally {
    Remove-LocalUser -SID $account.SID
}
